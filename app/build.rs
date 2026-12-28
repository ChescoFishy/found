//! Compiles Found's SVG artwork at build time using full `usvg` into a compact
//! binary command stream (`vectors.bin`) replayed by CoreGraphics at runtime.
//! Full SVG stays available during development/tests while zero SVG parser
//! ships inside the release binary.
use std::collections::HashMap;
use std::env;
use std::fs;
use std::path::PathBuf;
use usvg::tiny_skia_path::PathSegment;

#[path = "src/svg_art.rs"]
mod svg_art;

const OP_PUSH_TRANSFORM: u8 = 1;
const OP_POP_TRANSFORM: u8 = 2;
const OP_PUSH_LAYER: u8 = 3;
const OP_POP_LAYER: u8 = 4;
const OP_PUSH_CLIP: u8 = 5;
const OP_POP_CLIP: u8 = 6;
const OP_DRAW_PATH: u8 = 7;

fn main() {
    println!("cargo:rerun-if-changed=src/svg_art.rs");
    println!("cargo:rerun-if-changed=build.rs");

    let opts = usvg::Options::default();
    let mut blob = Vec::new();
    // Deduplicate identical drawings (e.g. themes whose small & large SVGs match).
    let mut dedup: HashMap<Vec<u8>, (usize, usize)> = HashMap::new();
    let mut folder_entries = Vec::new();

    for &key in svg_art::FOLDER_KEYS {
        for dark in [false, true] {
            for small in [false, true] {
                let shape = svg_art::folder_shape(key, dark, small)
                    .unwrap_or_else(|| panic!("missing folder_shape for {key}"));
                let svg = format!(
                    r#"<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">{shape}</svg>"#
                );
                let bytes = compile_svg(&svg, &opts, &format!("{key} dark={dark} small={small}"));
                let (off, len) = intern(&mut blob, &mut dedup, bytes);
                folder_entries.push((key, dark, small, off, len));
            }
        }
    }

    let mut intro_entries = Vec::new();
    for (name, svg) in svg_art::intro_svgs() {
        let bytes = compile_svg(&svg, &opts, name);
        let (off, len) = intern(&mut blob, &mut dedup, bytes);
        intro_entries.push((name, off, len));
    }

    let mut sign_entries = Vec::new();
    for (name, svg) in svg_art::signs() {
        let bytes = compile_svg(&svg, &opts, name);
        let (off, len) = intern(&mut blob, &mut dedup, bytes);
        sign_entries.push((name, off, len));
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR").expect("OUT_DIR"));
    fs::write(out_dir.join("vectors.bin"), &blob).expect("write vectors.bin");

    let mut code = String::new();
    code.push_str(
        "static BLOB: &[u8] = include_bytes!(concat!(env!(\"OUT_DIR\"), \"/vectors.bin\"));\n\n",
    );
    code.push_str("pub fn folder_bytes(key: &str, dark: bool, small: bool) -> Option<&'static [u8]> {\n");
    code.push_str("    let (off, len) = match (key, dark, small) {\n");
    for (key, dark, small, off, len) in folder_entries {
        code.push_str(&format!(
            "        ({key:?}, {dark}, {small}) => ({off}, {len}),\n"
        ));
    }
    code.push_str("        _ => return None,\n    };\n    Some(&BLOB[off..off + len])\n}\n\n");

    code.push_str("pub fn named_bytes(name: &str) -> &'static [u8] {\n");
    code.push_str("    let (off, len) = match name {\n");
    for (name, off, len) in intro_entries {
        code.push_str(&format!("        {name:?} => ({off}, {len}),\n"));
    }
    code.push_str("        _ => panic!(\"unknown compiled vector {name}\"),\n    };\n    &BLOB[off..off + len]\n}\n\n");

    code.push_str("pub fn sign_bytes(name: &str) -> Option<&'static [u8]> {\n");
    code.push_str("    let (off, len) = match name {\n");
    for (name, off, len) in sign_entries {
        code.push_str(&format!("        {name:?} => ({off}, {len}),\n"));
    }
    code.push_str("        _ => return None,\n    };\n    Some(&BLOB[off..off + len])\n}\n");

    fs::write(out_dir.join("vectors.rs"), code).expect("write vectors.rs");
}

fn intern(
    blob: &mut Vec<u8>,
    dedup: &mut HashMap<Vec<u8>, (usize, usize)>,
    bytes: Vec<u8>,
) -> (usize, usize) {
    if let Some(&span) = dedup.get(&bytes) {
        return span;
    }
    let off = blob.len();
    let len = bytes.len();
    blob.extend_from_slice(&bytes);
    dedup.insert(bytes, (off, len));
    (off, len)
}

fn compile_svg(svg: &str, opts: &usvg::Options, label: &str) -> Vec<u8> {
    let tree = usvg::Tree::from_str(svg, opts)
        .unwrap_or_else(|e| panic!("failed to parse SVG `{label}`: {e}"));
    let mut out = Vec::new();
    push_f32(&mut out, tree.size().width());
    push_f32(&mut out, tree.size().height());
    emit_group(&mut out, tree.root(), label);
    out
}

fn emit_group(out: &mut Vec<u8>, group: &usvg::Group, label: &str) {
    assert!(
        group.filters().is_empty() && group.mask().is_none(),
        "SVG `{label}` uses filters or masks not yet supported by the CoreGraphics replayer"
    );
    let tf = group.transform();
    let has_tf = !tf.is_identity();
    if has_tf {
        out.push(OP_PUSH_TRANSFORM);
        push_transform(out, tf);
    }
    let has_clip = group.clip_path().is_some();
    if let Some(clip) = group.clip_path() {
        emit_clip(out, clip, label);
    }
    let opacity = group.opacity().get();
    let has_layer = opacity < 1.0;
    if has_layer {
        out.push(OP_PUSH_LAYER);
        push_f32(out, opacity);
    }
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => emit_group(out, g, label),
            usvg::Node::Path(p) => emit_path(out, p, label),
            usvg::Node::Text(t) => emit_group(out, t.flattened(), label),
            usvg::Node::Image(_) => {
                panic!("SVG `{label}` contains raster <image> not supported in compiled vectors")
            }
        }
    }
    if has_layer {
        out.push(OP_POP_LAYER);
    }
    if has_clip {
        out.push(OP_POP_CLIP);
    }
    if has_tf {
        out.push(OP_POP_TRANSFORM);
    }
}

fn emit_clip(out: &mut Vec<u8>, clip: &usvg::ClipPath, label: &str) {
    let mut paths = Vec::new();
    collect_clip_paths(clip.root(), clip.transform(), &mut paths, label);
    out.push(OP_PUSH_CLIP);
    push_u16(out, paths.len() as u16);
    for (tf, data, rule) in paths {
        push_transform(out, tf);
        out.push(rule);
        push_path_data(out, &data);
    }
}

fn collect_clip_paths(
    group: &usvg::Group,
    parent_tf: usvg::Transform,
    paths: &mut Vec<(usvg::Transform, usvg::tiny_skia_path::Path, u8)>,
    label: &str,
) {
    let tf = parent_tf.pre_concat(group.transform());
    for node in group.children() {
        match node {
            usvg::Node::Group(g) => collect_clip_paths(g, tf, paths, label),
            usvg::Node::Path(p) => {
                let rule = p.fill().map_or(0, |f| fill_rule(f.rule()));
                paths.push((tf, p.data().clone(), rule));
            }
            usvg::Node::Text(t) => collect_clip_paths(t.flattened(), tf, paths, label),
            usvg::Node::Image(_) => panic!("SVG `{label}` clipPath contains <image>"),
        }
    }
}

fn emit_path(out: &mut Vec<u8>, path: &usvg::Path, label: &str) {
    if !path.is_visible() {
        return;
    }
    out.push(OP_DRAW_PATH);
    out.push(match path.paint_order() {
        usvg::PaintOrder::FillAndStroke => 0,
        usvg::PaintOrder::StrokeAndFill => 1,
    });
    push_path_data(out, path.data());
    match path.fill() {
        None => out.push(0),
        Some(fill) => emit_fill(out, fill, label),
    }
    match path.stroke() {
        None => out.push(0),
        Some(stroke) => emit_stroke(out, stroke, label),
    }
}

fn emit_fill(out: &mut Vec<u8>, fill: &usvg::Fill, label: &str) {
    let rule = fill_rule(fill.rule());
    let opacity = fill.opacity().get();
    match fill.paint() {
        usvg::Paint::Color(c) => {
            out.push(1);
            out.push(rule);
            out.extend_from_slice(&[c.red, c.green, c.blue]);
            push_f32(out, opacity);
        }
        usvg::Paint::LinearGradient(lg) => {
            out.push(2);
            out.push(rule);
            push_f32(out, opacity);
            push_f32(out, lg.x1());
            push_f32(out, lg.y1());
            push_f32(out, lg.x2());
            push_f32(out, lg.y2());
            push_transform(out, lg.transform());
            push_stops(out, lg.stops());
        }
        usvg::Paint::RadialGradient(rg) => {
            out.push(3);
            out.push(rule);
            push_f32(out, opacity);
            push_f32(out, rg.fx());
            push_f32(out, rg.fy());
            push_f32(out, rg.fr().get());
            push_f32(out, rg.cx());
            push_f32(out, rg.cy());
            push_f32(out, rg.r().get());
            push_transform(out, rg.transform());
            push_stops(out, rg.stops());
        }
        usvg::Paint::Pattern(_) => {
            panic!("SVG `{label}` uses <pattern> fill not yet supported in compiled vectors")
        }
    }
}

fn emit_stroke(out: &mut Vec<u8>, stroke: &usvg::Stroke, label: &str) {
    match stroke.paint() {
        usvg::Paint::Color(c) => {
            out.push(1);
            out.extend_from_slice(&[c.red, c.green, c.blue]);
            push_f32(out, stroke.opacity().get());
            push_f32(out, stroke.width().get());
            out.push(match stroke.linejoin() {
                usvg::LineJoin::Miter | usvg::LineJoin::MiterClip => 0,
                usvg::LineJoin::Round => 1,
                usvg::LineJoin::Bevel => 2,
            });
            out.push(match stroke.linecap() {
                usvg::LineCap::Butt => 0,
                usvg::LineCap::Round => 1,
                usvg::LineCap::Square => 2,
            });
            push_f32(out, stroke.miterlimit().get());
            push_f32(out, stroke.dashoffset());
            let dashes = stroke.dasharray().unwrap_or(&[]);
            push_u16(out, dashes.len() as u16);
            for &d in dashes {
                push_f32(out, d);
            }
        }
        _ => panic!("SVG `{label}` uses non-solid stroke paint not yet supported"),
    }
}

fn fill_rule(rule: usvg::FillRule) -> u8 {
    match rule {
        usvg::FillRule::NonZero => 0,
        usvg::FillRule::EvenOdd => 1,
    }
}

fn push_stops(out: &mut Vec<u8>, stops: &[usvg::Stop]) {
    push_u16(out, stops.len() as u16);
    for s in stops {
        push_f32(out, s.offset().get());
        let c = s.color();
        out.extend_from_slice(&[c.red, c.green, c.blue]);
        push_f32(out, s.opacity().get());
    }
}

fn push_path_data(out: &mut Vec<u8>, path: &usvg::tiny_skia_path::Path) {
    let segs: Vec<_> = path.segments().collect();
    push_u16(out, segs.len() as u16);
    for seg in segs {
        match seg {
            PathSegment::MoveTo(p) => {
                out.push(0);
                push_f32(out, p.x);
                push_f32(out, p.y);
            }
            PathSegment::LineTo(p) => {
                out.push(1);
                push_f32(out, p.x);
                push_f32(out, p.y);
            }
            PathSegment::QuadTo(p1, p2) => {
                out.push(2);
                push_f32(out, p1.x);
                push_f32(out, p1.y);
                push_f32(out, p2.x);
                push_f32(out, p2.y);
            }
            PathSegment::CubicTo(p1, p2, p3) => {
                out.push(3);
                push_f32(out, p1.x);
                push_f32(out, p1.y);
                push_f32(out, p2.x);
                push_f32(out, p2.y);
                push_f32(out, p3.x);
                push_f32(out, p3.y);
            }
            PathSegment::Close => out.push(4),
        }
    }
}

fn push_transform(out: &mut Vec<u8>, tf: usvg::Transform) {
    // CoreGraphics CGAffineTransform order: a=sx, b=ky, c=kx, d=sy, tx, ty.
    for v in [tf.sx, tf.ky, tf.kx, tf.sy, tf.tx, tf.ty] {
        push_f32(out, v);
    }
}

fn push_f32(out: &mut Vec<u8>, v: f32) {
    out.extend_from_slice(&v.to_le_bytes());
}

fn push_u16(out: &mut Vec<u8>, v: u16) {
    out.extend_from_slice(&v.to_le_bytes());
}
