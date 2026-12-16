//! T0.6 memory bandwidth benchmark binary (plan §13.2).

use handcraft_core::hardware::measure_memory_bandwidth_gbps;

fn main() {
    let bw = measure_memory_bandwidth_gbps();
    println!("mem_bw_gbps={bw:.2}");
}
