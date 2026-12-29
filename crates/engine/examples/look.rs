//! Prints everything that was found out about a file.
fn main() {
    for f in std::env::args().skip(1) {
        let t = std::time::Instant::now();
        let r = match blendweigh_engine::weigh(f.as_ref()) {
            Ok(r) => r,
            Err(e) => {
                println!("{e}");
                continue;
            }
        };
        let sum: u64 = r.items.iter().map(|i| i.bytes).sum();
        println!("{} on disk {} inside {} sum {} {:?} in {:?}", r.version, r.on_disk, r.inside, sum, r.packing, t.elapsed());
        println!("{:?} preview {:?}", r.problems, r.preview.as_ref().map(|p| p.size));
        for t in blendweigh_engine::advice::for_file(&r).iter().take(12) {
            println!("TIP {:?} {} -> {}", t.saves, t.what, t.how);
        }
        for i in r.by_size().into_iter().take(25) {
            let i = &r.items[i];
            println!("{:>10} {:>10.0} {:<14} {:<28} {:?} {:?} copy {:?}", i.bytes, i.on_disk, i.kind.name(), i.name, i.state, i.numbers, i.copy_of);
            for p in i.parts.iter().take(6) {
                println!("               {:>10} {:>6}  {} {}", p.bytes, p.blocks, p.what, p.name);
            }
            for l in &i.repeats {
                println!("               {:?}", l);
            }
            for l in &i.links {
                println!("               {:?}", l);
            }
        }
    }
}
