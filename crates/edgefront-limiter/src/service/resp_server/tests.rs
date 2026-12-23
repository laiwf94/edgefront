use super::*;

use std::time::Instant;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;

use crate::clock::ManualClock;
use crate::service::resp_cmds::KeyspaceOptions;

/// 1 January 2027, in Unix nanoseconds.
const T0: u64 = 1_798_761_600_000_000_000;

struct Running {
    addr: std::net::SocketAddr,
    commands: Arc<RedisCommands>,
    stop: Option<oneshot::Sender<()>>,
    task: JoinHandle<ServeReport>,
}

impl Running {
    async fn start(server: impl FnOnce(Arc<RedisCommands>) -> RedisServer) -> Running {
        Running::start_with(Arc::new(RedisCommands::new(&small())), server).await
    }

    async fn start_with(
        commands: Arc<RedisCommands>,
        server: impl FnOnce(Arc<RedisCommands>) -> RedisServer,
    ) -> Running {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let (stop, stopped) = oneshot::channel();
        let server = server(commands.clone());
        assert!(Arc::ptr_eq(server.commands(), &commands));
        let task = tokio::spawn(server.serve(listener, async {
            let _ = stopped.await;
        }));
        Running {
            addr,
            commands,
            stop: Some(stop),
            task,
        }
    }

    async fn stop(mut self) -> ServeReport {
        let _ = self.stop.take().unwrap().send(());
        tokio::time::timeout(Duration::from_secs(5), self.task)
            .await
            .expect("the listener stops")
            .unwrap()
    }
}

fn small() -> KeyspaceOptions {
    KeyspaceOptions {
        max_memory: 1 << 20,
        shards: 4,
    }
}

/// Sends `request` and reads until `answer` is whole.
async fn ask(conn: &mut TcpStream, request: &[u8], answer: &[u8]) {
    conn.write_all(request).await.unwrap();
    let mut got = vec![0; answer.len()];
    tokio::time::timeout(Duration::from_secs(5), conn.read_exact(&mut got))
        .await
        .expect("an answer")
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&got),
        String::from_utf8_lossy(answer)
    );
}

/// Reads to the end of the stream.
async fn rest(conn: &mut TcpStream) -> Vec<u8> {
    let mut got = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), conn.read_to_end(&mut got))
        .await
        .expect("the connection closes")
        .unwrap();
    got
}

#[tokio::test]
async fn connections_share_one_keyspace_and_answer_pipelines() {
    let server = Running::start(RedisServer::new).await;
    let mut a = TcpStream::connect(server.addr).await.unwrap();
    let mut b = TcpStream::connect(server.addr).await.unwrap();
    // A pipeline of three is answered in order, in one go.
    ask(
        &mut a,
        b"*2\r\n$4\r\nINCR\r\n$1\r\nk\r\n*2\r\n$4\r\nINCR\r\n$1\r\nk\r\nPING\r\n",
        b":1\r\n:2\r\n+PONG\r\n",
    )
    .await;
    ask(&mut b, b"INCR k\r\n", b":3\r\n").await;
    ask(
        &mut b,
        b"CL.THROTTLE t 4 1 60\r\n",
        b"*5\r\n:0\r\n:5\r\n:4\r\n:-1\r\n:60\r\n",
    )
    .await;
    // Ids count up from 1 in the order connections were accepted.
    ask(&mut a, b"CLIENT ID\r\n", b":1\r\n").await;
    ask(&mut b, b"CLIENT ID\r\n", b":2\r\n").await;
    // An unknown command is answered and the connection carries on.
    ask(
        &mut a,
        b"NOSUCH x\r\n",
        b"-ERR unknown command 'NOSUCH', with args beginning with: 'x' \r\n",
    )
    .await;
    ask(&mut a, b"QUIT\r\n", b"+OK\r\n").await;
    assert_eq!(rest(&mut a).await, b"");
    // The QUIT connection's commands are counted: its task added them in
    // the same poll that closed it, and shutdown waits for that poll.
    let report = server.stop().await;
    assert_eq!(report.connections, 2);
    assert_eq!(report.refused, 0);
    // a's six commands, QUIT among them; b was still open at shutdown.
    assert_eq!(report.commands, 6);
    assert_eq!(rest(&mut b).await, b"");
}

#[tokio::test]
async fn expired_keys_are_swept_without_a_command_touching_them() {
    let clock = Arc::new(ManualClock::new(T0));
    let commands = Arc::new(RedisCommands::with_clock(&small(), clock.clone()));
    let server = Running::start_with(commands, |c| {
        RedisServer::new(c).with_sweep_every(Duration::from_millis(2))
    })
    .await;
    let mut a = TcpStream::connect(server.addr).await.unwrap();
    ask(&mut a, b"SET a 1 PX 10\r\nSET b 1\r\n", b"+OK\r\n+OK\r\n").await;
    let held = server.commands.keyspace().stats(T0).used_memory;
    assert!(held > 0);
    clock.advance(11_000_000);
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let now = T0 + 11_000_000;
        let stats = server.commands.keyspace().stats(now);
        // Only b, which never expires, is still charged.
        if stats.used_memory < held {
            assert_eq!(stats.keys, 1);
            assert_eq!(stats.used_memory, held / 2);
            break;
        }
        assert!(Instant::now() < deadline, "the sweep never ran");
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    server.stop().await;
}

#[tokio::test]
async fn a_connection_over_the_limit_is_told_and_closed() {
    let server = Running::start(|c| RedisServer::new(c).with_max_connections(1)).await;
    let mut a = TcpStream::connect(server.addr).await.unwrap();
    ask(&mut a, b"PING\r\n", b"+PONG\r\n").await;
    let mut b = TcpStream::connect(server.addr).await.unwrap();
    assert_eq!(rest(&mut b).await, MAX_CLIENTS_ERROR);
    // The first is untouched.
    ask(&mut a, b"PING\r\n", b"+PONG\r\n").await;
    drop(a);
    // Once it has gone, a new connection is served.
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let mut c = TcpStream::connect(server.addr).await.unwrap();
        c.write_all(b"PING\r\n").await.unwrap();
        let mut got = [0; 7];
        let n = c.read(&mut got).await.unwrap();
        if &got[..n] == b"+PONG\r\n" {
            break;
        }
        assert!(Instant::now() < deadline, "the slot never came back");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let report = server.stop().await;
    assert!(report.refused >= 1);
    // a, then the first connection that found the slot free again.
    assert_eq!(report.connections, 2);
}

#[tokio::test]
async fn credentials_are_required_when_set() {
    let server = Running::start(|c| {
        RedisServer::new(c)
            .with_credentials(Credentials::password("s3cret"))
            .with_limits(Limits {
                max_inline: 64,
                ..Limits::default()
            })
    })
    .await;
    let mut a = TcpStream::connect(server.addr).await.unwrap();
    ask(
        &mut a,
        b"INCR k\r\n",
        b"-NOAUTH Authentication required.\r\n",
    )
    .await;
    ask(&mut a, b"AUTH s3cret\r\nINCR k\r\n", b"+OK\r\n:1\r\n").await;
    // The limits given are the connection's: an inline line over 64 bytes
    // is a protocol error that closes it.
    a.write_all(&[b'x'; 100]).await.unwrap();
    assert_eq!(
        rest(&mut a).await,
        b"-ERR Protocol error: too big inline request\r\n"
    );
    server.stop().await;
}
