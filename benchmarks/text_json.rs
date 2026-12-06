use std::collections::HashMap;
use std::hint::black_box;

fn run_workload(n: i64) -> usize {
    let mut total_len: usize = 0;
    for i in 0..n {
        let cleaned = black_box("  meridian-service  ").trim();
        let replaced = cleaned.replace('-', "_");
        let mut map = HashMap::new();
        map.insert("service", replaced);
        map.insert("iter", i.to_string());
        let payload = format!(
            "{{\"service\":\"{}\",\"iter\":{}}}",
            map.get("service").unwrap(),
            i
        );
        total_len += payload.len();
    }
    total_len
}

fn main() {
    println!("{}", run_workload(50000));
}
