//! Blurs pictures by hand, to look at the result or to measure it. Lines on the input:
//! IN OUT LABEL X Y W H, with the box in parts of the picture from 0 to 1. No box: IN OUT

use redactor::{redact_jpeg, Thing};

fn main() {
    for line in std::io::stdin().lines().map_while(Result::ok) {
        let part: Vec<&str> = line.split('\t').collect();
        let number = |i: usize| part[i].parse::<f32>().expect("a number");
        let thing = (part.len() == 7).then(|| Thing { label: part[2].into(), x: number(3), y: number(4), w: number(5), h: number(6) });
        let jpeg = std::fs::read(part[0]).expect("the picture");
        match redact_jpeg(&jpeg, thing.as_ref()) {
            Ok(out) => std::fs::write(part[1], out).expect("a place to write"),
            Err(e) => eprintln!("{}: {e}", part[0]),
        }
    }
}
