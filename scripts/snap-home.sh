#!/bin/bash
# A made-up home folder for scripts/snap.sh: a developer's, with a bit of
# everything. The dates are fixed, so two pictures can be compared.
set -euo pipefail
home="$1"
mkdir -p "$home"
cd "$home"
mkdir -p Applications Desktop Documents Downloads Movies Music Pictures Public Library \
    Projects/{orbit,lantern,dotfiles,field-notes,tide-api} \
    Documents/{Contracts,Invoices,Reading,Travel} \
    Pictures/{Lisbon,Screenshots}
# Of a size, without taking it: the rest of the file is a hole.
file() { mkdir -p "$(dirname "$1")"; [[ -e "$1" ]] || : >"$1"; [[ "${2:-0}" == 0 ]] || truncate -s "$2" "$1" 2>/dev/null || dd if=/dev/zero of="$1" bs=1 count=0 seek="$2" 2>/dev/null; }
cd Projects/orbit
mkdir -p src/{engine,render,ui} tests docs assets/icons .git scripts
printf '# Orbit\n\nA small orbital mechanics playground.\n' >README.md
printf '[package]\nname = "orbit"\nversion = "0.4.1"\nedition = "2024"\n' >Cargo.toml
printf 'fn main() {\n    let sky = orbit::Sky::new();\n    println!("{} bodies", sky.len());\n}\n' >src/main.rs
printf '{\n  "gravity": 6.674e-11,\n  "bodies": 9\n}\n' >config.json
printf 'body { background: #0b1020; }\n' >docs/style.css
cat >src/lib.rs <<'END'
//! A sky full of bodies that pull on each other.
use std::f64::consts::TAU;

/// Newton's constant, in SI units.
const G: f64 = 6.674e-11;

#[derive(Clone, Debug, Default)]
pub struct Body {
    pub name: String,
    pub mass: f64,
    pub at: [f64; 3],
    pub speed: [f64; 3],
}

pub struct Sky {
    bodies: Vec<Body>,
    /// Seconds since the first of January.
    pub time: f64,
}

impl Sky {
    pub fn new() -> Self {
        let sun = Body { name: "Sun".into(), mass: 1.989e30, ..Default::default() };
        Self { bodies: vec![sun], time: 0.0 }
    }
    pub fn len(&self) -> usize {
        self.bodies.len()
    }
    /* One step, with the speeds half a step ahead.
       Energy stays where it is that way. */
    pub fn step(&mut self, dt: f64) {
        for i in 0..self.bodies.len() {
            let pull = self.pull_on(i);
            let body = &mut self.bodies[i];
            for axis in 0..3 {
                body.speed[axis] += pull[axis] * dt;
                body.at[axis] += body.speed[axis] * dt;
            }
        }
        self.time = (self.time + dt) % TAU; // wraps around
    }
    fn pull_on(&self, i: usize) -> [f64; 3] {
        let here = &self.bodies[i];
        let mut sum = [0.0; 3];
        for (j, other) in self.bodies.iter().enumerate() {
            if i == j {
                continue;
            }
            let away: Vec<f64> = (0..3).map(|a| other.at[a] - here.at[a]).collect();
            let far = away.iter().map(|d| d * d).sum::<f64>().sqrt().max(1e-9);
            for axis in 0..3 {
                sum[axis] += G * other.mass * away[axis] / far.powi(3);
            }
        }
        sum
    }
}
END
cat >benchmark.py <<'END'
"""How long a year takes, for skies of different sizes."""
import subprocess
import time

SIZES = [10, 100, 1_000]


def run(size: int) -> float:
    # The first run also warms the cache.
    start = time.perf_counter()
    subprocess.run(["orbit", "--bodies", str(size)], check=True)
    return time.perf_counter() - start


if __name__ == "__main__":
    for size in SIZES:
        print(f"{size:>6} bodies: {run(size):.2f} s")
END
cat >docs/design.md <<'END'
# Design

Orbit keeps the numbers apart from the picture. The engine knows
nothing about windows, and the renderer never moves a body.

## The step

Leapfrog, because energy does not drift away with it.
END
file Cargo.lock 48213; file LICENSE 1069; file .gitignore 31; file Makefile 612
file src/camera.rs 8921; file src/engine/kepler.rs 14322; file src/engine/integrator.rs 9921
file src/render/trails.rs 7712; file src/render/shader.wgsl 3301; file src/ui/panel.tsx 4410; file src/ui/theme.ts 1280
file tests/orbits.rs 6100; file docs/index.html 1840; file scripts/deploy.sh 940
file notes.txt 733; file orbit-0.4.1.dmg 18400000; file telemetry.csv 912000
cd "$home"
file Projects/lantern/package.json 1450; file Projects/lantern/index.ts 3300
file Projects/dotfiles/.zshrc 2100; file Projects/dotfiles/install.sh 890
file Projects/tide-api/main.go 5400; file Projects/tide-api/schema.sql 3100
file Projects/field-notes/2026-12.md 9000; file Projects/scratch.ipynb 45000; file Projects/roadmap.md 3000
file "Documents/Quarterly Report.pages" 2400000; file Documents/Budget.xlsx 88000; file Documents/Thesis.pdf 5400000
file "Documents/Letter to the landlord.docx" 32000; file Documents/ideas.md 1900; file Documents/Résumé.pdf 210000
file Documents/Contracts/lease.pdf 900000; file Documents/Invoices/2026-11.pdf 72000; file Documents/Reading/list.txt 800
file "Downloads/Figma 126.dmg" 163000000; file Downloads/dataset.zip 48000000; file Downloads/IMG_2041.HEIC 3100000
file Downloads/invoice-0093.pdf 81000; file "Downloads/a very long file name that somebody forgot to shorten before sending it.pdf" 420000
file Movies/demo.mov 220000000; file "Music/Field Recording.m4a" 9100000; file Desktop/todo.txt 300
# Real pictures, for the previews.
if [[ -d /System/Library/Desktop\ Pictures ]]; then
    n=0
    for from in /System/Library/CoreServices/DefaultDesktop.heic /System/Library/Desktop\ Pictures/*.heic /System/Library/Desktop\ Pictures/.thumbnails/*.heic; do
        [[ -f "$from" ]] || continue
        cache="$(dirname "$home")/../pictures"
        mkdir -p "$cache"
        n=$((n + 1))
        [[ -f "$cache/$n.jpg" ]] || sips -s format jpeg -Z 900 "$from" --out "$cache/$n.jpg" >/dev/null 2>&1 || true
        [[ -f "$cache/$n.jpg" ]] && cp "$cache/$n.jpg" "Pictures/Lisbon/DSC_010$n.jpg"
        ((n < 9)) || break
    done
    for pair in "1:Desktop/Wallpaper.jpg" "2:Pictures/Cover.jpg" "3:Projects/orbit/preview.jpg"; do
        from="$(dirname "$home")/../pictures/${pair%%:*}.jpg"
        [[ -f "$from" ]] && cp "$from" "${pair#*:}" || true
    done
fi
# Deepest first, or the folders would get the date of now.
i=0
find . -depth -mindepth 1 -not -path './Library*' | LC_ALL=C sort -r | while IFS= read -r f; do
    i=$((i + 1))
    touch -t "2026$(printf '%02d%02d%02d%02d' $((12 - i % 7)) $((1 + i * 7 % 27)) $((8 + i % 12)) $((i * 13 % 60)))" "$f"
done
# An older download of a project, for comparing two panes.
cp -cpR "$home/Projects/orbit" "$home/Downloads/orbit-main"
(
    cd "$home/Downloads/orbit-main"
    rm telemetry.csv orbit-0.4.1.dmg
    file CHANGELOG.md 2100
    touch -t 202611021200 README.md
    touch -t 202612241200 notes.txt
    truncate -s 90 config.json
    touch -r "$home/Projects/orbit/config.json" config.json
    touch -t 202610101200 CHANGELOG.md . ..
)
# Archives to go into and tables to read, in a folder nothing else looks at.
(
    cd "$home/Public"
    # Without the notes macOS adds about each file.
    export COPYFILE_DISABLE=1
    mkdir made
    cp -cpR "$home/Projects/orbit" made/orbit-0.4.0
    rm made/orbit-0.4.0/{telemetry.csv,orbit-0.4.1.dmg,preview.jpg}
    find made -exec touch -t 202611021200 {} +
    (cd made && zip -qrX ../orbit-0.4.0.zip orbit-0.4.0)
    tar -czf orbit-0.4.0.tar.gz -C made orbit-0.4.0
    tar -cJf docs.tar.xz -C made/orbit-0.4.0 docs README.md
    (cd made/orbit-0.4.0 && zip -qX -P orbit ../../secret.zip README.md config.json)
    head -c 1800 orbit-0.4.0.tar.gz >"half a download.tar.gz"
    rm -r made
    {
        echo 'name,kind,mass (kg),radius (km),moons,found by,first seen'
        echo 'Mercury,planet,3.30e23,2439.7,0,,'
        echo 'Venus,planet,4.87e24,6051.8,0,,'
        echo 'Earth,planet,5.97e24,6371.0,1,,'
        echo 'Mars,planet,6.42e23,3389.5,2,,'
        echo 'Jupiter,planet,1.90e27,69911,95,,'
        echo 'Saturn,planet,5.68e26,58232,146,,'
        echo 'Uranus,planet,8.68e25,25362,28,"Herschel, William",1781-03-13'
        echo 'Neptune,planet,1.02e26,24622,16,"Galle, Johann",1846-09-23'
        echo 'Pluto,dwarf planet,1.30e22,1188.3,5,"Tombaugh, Clyde",1930-02-18'
        echo 'Ceres,dwarf planet,9.38e20,469.7,0,"Piazzi, Giuseppe",1801-01-01'
    } >bodies.csv
    printf '[\n  {"id": 1, "name": "Voyager 1", "speed": 16.9, "alive": true},\n  {"id": 2, "name": "Pioneer 10", "speed": 11.9, "alive": false},\n  {"id": 3, "name": "New Horizons", "speed": 13.6, "alive": true}\n]\n' >probes.json
    /usr/bin/sqlite3 orbit.sqlite >/dev/null <<'SQL'
create table bodies (id integer primary key, name text not null, mass real, note text, picture blob);
insert into bodies values (1,'Sun',1.989e30,null,x'00010203'),(2,'Earth',5.97e24,'home',null),(3,'Moon',7.35e22,'',null);
create table runs (id integer primary key, started text, steps integer, seconds real);
with recursive n(i) as (select 1 union all select i+1 from n where i<800)
insert into runs select i, date('2026-01-01', i||' hours'), i*1000, i*0.37 from n;
create view long_runs as select * from runs where seconds > 100;
SQL
    touch -t 202611031200 ./* .
)
