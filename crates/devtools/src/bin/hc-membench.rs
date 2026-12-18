//! Memory bandwidth benchmark binary.

use handcraft_core::hardware::measure_memory_bandwidth_gbps;

fn main() {
    let bw = measure_memory_bandwidth_gbps();
    println!("mem_bw_gbps={bw:.2}");
}
