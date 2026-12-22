// go-chi/httprate with go-chi/httprate-redis as its counter, pointed at
// edgefront unchanged; then go-redis sending CL.THROTTLE and an INCR and
// EXPIRE window in a MULTI, in RESP3 (go-redis's default) and RESP2.
// Exits non-zero, saying what differed, when edgefront answers anything
// differently from Redis.
package main

import (
	"context"
	"fmt"
	"net/http"
	"net/http/httptest"
	"os"
	"reflect"
	"strconv"
	"strings"
	"time"

	"github.com/go-chi/httprate"
	httprateredis "github.com/go-chi/httprate-redis"
	"github.com/redis/go-redis/v9"
)

var cell = [][]int64{
	{0, 5, 4, -1, 60},
	{0, 5, 3, -1, 120},
	{0, 5, 2, -1, 180},
	{0, 5, 1, -1, 240},
	{0, 5, 0, -1, 300},
	{1, 5, 0, 60, 300},
}

func fail(format string, args ...any) {
	fmt.Fprintf(os.Stderr, "go: "+format+"\n", args...)
	os.Exit(1)
}

func expect(what string, got, want any) {
	if !reflect.DeepEqual(got, want) {
		fail("%s: got %v, want %v", what, got, want)
	}
}

// httprate counts a sliding window from the current and previous fixed
// windows; the requests below are sent away from a window's end so that
// they all land in one.
func waitOutWindowEnd(window time.Duration) {
	now := time.Now()
	if left := now.Truncate(window).Add(window).Sub(now); left < 2*time.Second {
		time.Sleep(left + 100*time.Millisecond)
	}
}

func httprateWindow(port uint16) {
	var errs []error
	limiter := httprate.Limit(5, time.Minute,
		httprate.WithKeyByIP(),
		httprateredis.WithRedisLimitCounter(&httprateredis.Config{
			Host: "127.0.0.1",
			Port: port,
			// Any Redis error is a 428 rather than a silent switch to an
			// in-memory counter, so the test sees it.
			FallbackDisabled: true,
			OnError:          func(err error) { errs = append(errs, err) },
		}),
	)
	h := limiter(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {}))
	waitOutWindowEnd(time.Minute)
	send := func(ip string) (int, string) {
		req := httptest.NewRequest("GET", "/", nil)
		req.RemoteAddr = ip + ":40000"
		rec := httptest.NewRecorder()
		h.ServeHTTP(rec, req)
		return rec.Code, rec.Header().Get("X-RateLimit-Remaining")
	}
	var codes []int
	var remaining []string
	for range 7 {
		c, rem := send("203.0.113.7")
		codes = append(codes, c)
		remaining = append(remaining, rem)
	}
	expect("httprate 5/min, 7 requests", codes, []int{200, 200, 200, 200, 200, 429, 429})
	expect("httprate X-RateLimit-Remaining", remaining, []string{"4", "3", "2", "1", "0", "0", "0"})
	c, _ := send("203.0.113.8")
	expect("httprate, another address", c, 200)
	if len(errs) > 0 {
		fail("httprate-redis errors: %v", errs)
	}
}

func clientCommands(port uint16, protocol int) {
	ctx := context.Background()
	rdb := redis.NewClient(&redis.Options{
		Addr:     "127.0.0.1:" + strconv.Itoa(int(port)),
		Protocol: protocol,
	})
	defer rdb.Close()
	if err := rdb.Ping(ctx).Err(); err != nil {
		fail("PING in RESP%d: %v", protocol, err)
	}
	key := fmt.Sprintf("cell:go:%d", protocol)
	var got [][]int64
	for range 6 {
		v, err := rdb.Do(ctx, "CL.THROTTLE", key, 4, 1, 60).Int64Slice()
		if err != nil {
			fail("CL.THROTTLE in RESP%d: %v", protocol, err)
		}
		got = append(got, v)
	}
	expect(fmt.Sprintf("CL.THROTTLE in RESP%d", protocol), got, cell)

	// A fixed window: INCR then EXPIRE NX in one MULTI.
	key = fmt.Sprintf("window:go:%d", protocol)
	var counts []int64
	var set []bool
	for range 3 {
		var incr *redis.IntCmd
		var exp *redis.BoolCmd
		_, err := rdb.TxPipelined(ctx, func(p redis.Pipeliner) error {
			incr = p.Incr(ctx, key)
			exp = p.ExpireNX(ctx, key, time.Minute)
			return nil
		})
		if err != nil {
			fail("MULTI INCR, EXPIRE NX in RESP%d: %v", protocol, err)
		}
		counts = append(counts, incr.Val())
		set = append(set, exp.Val())
	}
	expect("MULTI INCR", counts, []int64{1, 2, 3})
	expect("MULTI EXPIRE NX", set, []bool{true, false, false})
	if ttl := rdb.TTL(ctx, key).Val(); ttl < 59*time.Second || ttl > time.Minute {
		fail("TTL after EXPIRE 60: %v", ttl)
	}
	expect("MGET", rdb.MGet(ctx, key, "missing").Val(), []any{"3", nil})

	// Unsupported commands are refused and the connection carries on.
	err := rdb.Eval(ctx, "return 1", nil).Err()
	if err == nil || !strings.Contains(err.Error(), "does not run scripts") {
		fail("EVAL in RESP%d: %v", protocol, err)
	}
	if err := rdb.Ping(ctx).Err(); err != nil {
		fail("PING after EVAL: %v", err)
	}
}

func main() {
	port, err := strconv.ParseUint(os.Getenv("EDGEFRONT_PORT"), 10, 16)
	if err != nil {
		fail("EDGEFRONT_PORT: %v", err)
	}
	httprateWindow(uint16(port))
	clientCommands(uint16(port), 3)
	clientCommands(uint16(port), 2)
	fmt.Println("go: httprate-redis and go-redis ok")
}
