#![no_main]

use edgefront_cache::media::image::options::{ImageOptions, Limits, origin_query};
use http::header::{HeaderMap, HeaderName, HeaderValue};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    // The first line is the query, each further line a `name: value`
    // header. Small limits on odd lengths reach the clamping paths.
    let mut lines = data.split(|&b| b == b'\n');
    let Ok(query) = std::str::from_utf8(lines.next().unwrap_or_default()) else {
        return;
    };
    let mut headers = HeaderMap::new();
    for line in lines {
        let Some(colon) = line.iter().position(|&b| b == b':') else {
            continue;
        };
        if let (Ok(n), Ok(v)) = (
            HeaderName::from_bytes(&line[..colon]),
            HeaderValue::from_bytes(&line[colon + 1..]),
        ) {
            headers.append(n, v);
        }
    }
    let limits = if data.len() % 2 == 1 {
        Limits {
            max_dimension: 1 + (data.len() as u32 % 3000),
            max_output_pixels: 1 + (data.len() as u64 * 7919 % 4_000_000),
        }
    } else {
        Limits::default()
    };
    match ImageOptions::parse(query, &headers, &limits) {
        Ok(Some(o)) => {
            // Inside the limits whatever was asked.
            assert!(
                o.width()
                    .is_none_or(|w| (1..=limits.max_dimension).contains(&w))
            );
            assert!(
                o.height()
                    .is_none_or(|h| (1..=limits.max_dimension).contains(&h))
            );
            if let (Some(w), Some(h)) = (o.width(), o.height()) {
                assert!(u64::from(w) * u64::from(h) <= limits.max_output_pixels);
            } else {
                assert!(!o.fit().needs_box());
            }
            assert!(o.quality().is_none_or(|q| (1..=100).contains(&q)));
            // The canonical query parses back, without headers, to itself.
            let canonical = o.to_query();
            let again = ImageOptions::parse(&canonical, &HeaderMap::new(), &limits)
                .unwrap()
                .unwrap();
            assert_eq!(again.to_query(), canonical);
            assert_eq!(origin_query(&canonical), "");
        }
        Ok(None) => assert_eq!(
            origin_query(query),
            query
                .split('&')
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
                .join("&")
        ),
        Err(e) => assert!(!e.to_string().is_empty()),
    }
});
