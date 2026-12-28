//! Replays build-time compiled vector artwork (compiled from full SVG by
//! `build.rs` using `usvg`) directly into macOS CoreGraphics, so no SVG parser
//! or SVG strings ship in the release binary.
use super::*;
use std::ffi::c_void;

include!(concat!(env!("OUT_DIR"), "/vectors.rs"));

const OP_PUSH_TRANSFORM: u8 = 1;
const OP_POP_TRANSFORM: u8 = 2;
const OP_PUSH_LAYER: u8 = 3;
const OP_POP_LAYER: u8 = 4;
const OP_PUSH_CLIP: u8 = 5;
const OP_POP_CLIP: u8 = 6;
const OP_DRAW_PATH: u8 = 7;

#[repr(C)]
#[derive(Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Clone, Copy)]
struct CGAffineTransform {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    tx: f64,
    ty: f64,
}

type CGContextRef = *mut c_void;
type CGColorSpaceRef = *mut c_void;
type CGMutablePathRef = *mut c_void;
type CGPathRef = *const c_void;
type CGGradientRef = *mut c_void;
type CFStringRef = *const c_void;

const K_CG_IMAGE_ALPHA_PREMULTIPLIED_LAST: u32 = 1;
const K_CG_GRADIENT_EXTEND: u32 = 3;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: CFStringRef;
    fn CGColorSpaceCreateWithName(name: CFStringRef) -> CGColorSpaceRef;
    fn CGColorSpaceRelease(space: CGColorSpaceRef);
    fn CGBitmapContextCreate(
        data: *mut c_void,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        space: CGColorSpaceRef,
        bitmap_info: u32,
    ) -> CGContextRef;
    fn CGContextRelease(c: CGContextRef);
    fn CGContextSetShouldAntialias(c: CGContextRef, should: bool);
    fn CGContextSetAllowsAntialiasing(c: CGContextRef, allows: bool);
    fn CGContextSaveGState(c: CGContextRef);
    fn CGContextRestoreGState(c: CGContextRef);
    fn CGContextTranslateCTM(c: CGContextRef, tx: f64, ty: f64);
    fn CGContextScaleCTM(c: CGContextRef, sx: f64, sy: f64);
    fn CGContextConcatCTM(c: CGContextRef, transform: CGAffineTransform);
    fn CGContextSetAlpha(c: CGContextRef, alpha: f64);
    fn CGContextBeginTransparencyLayer(c: CGContextRef, aux: *const c_void);
    fn CGContextEndTransparencyLayer(c: CGContextRef);
    fn CGContextSetRGBFillColor(c: CGContextRef, r: f64, g: f64, b: f64, a: f64);
    fn CGContextSetRGBStrokeColor(c: CGContextRef, r: f64, g: f64, b: f64, a: f64);
    fn CGContextSetLineWidth(c: CGContextRef, width: f64);
    fn CGContextSetLineJoin(c: CGContextRef, join: i32);
    fn CGContextSetLineCap(c: CGContextRef, cap: i32);
    fn CGContextSetMiterLimit(c: CGContextRef, limit: f64);
    fn CGContextSetLineDash(c: CGContextRef, phase: f64, lengths: *const f64, count: usize);
    fn CGContextAddPath(c: CGContextRef, path: CGPathRef);
    fn CGContextFillPath(c: CGContextRef);
    fn CGContextEOFillPath(c: CGContextRef);
    fn CGContextStrokePath(c: CGContextRef);
    fn CGContextClip(c: CGContextRef);
    fn CGContextEOClip(c: CGContextRef);
    fn CGGradientCreateWithColorComponents(
        space: CGColorSpaceRef,
        components: *const f64,
        locations: *const f64,
        count: usize,
    ) -> CGGradientRef;
    fn CGGradientRelease(gradient: CGGradientRef);
    fn CGContextDrawLinearGradient(
        c: CGContextRef,
        gradient: CGGradientRef,
        start: CGPoint,
        end: CGPoint,
        options: u32,
    );
    fn CGContextDrawRadialGradient(
        c: CGContextRef,
        gradient: CGGradientRef,
        start_center: CGPoint,
        start_radius: f64,
        end_center: CGPoint,
        end_radius: f64,
        options: u32,
    );
    fn CGPathCreateMutable() -> CGMutablePathRef;
    fn CGPathRelease(path: CGPathRef);
    fn CGPathMoveToPoint(path: CGMutablePathRef, m: *const c_void, x: f64, y: f64);
    fn CGPathAddLineToPoint(path: CGMutablePathRef, m: *const c_void, x: f64, y: f64);
    fn CGPathAddQuadCurveToPoint(
        path: CGMutablePathRef,
        m: *const c_void,
        cpx: f64,
        cpy: f64,
        x: f64,
        y: f64,
    );
    fn CGPathAddCurveToPoint(
        path: CGMutablePathRef,
        m: *const c_void,
        cp1x: f64,
        cp1y: f64,
        cp2x: f64,
        cp2y: f64,
        x: f64,
        y: f64,
    );
    fn CGPathCloseSubpath(path: CGMutablePathRef);
}

/// Rasterize a compiled theme folder icon into a `pixels x pixels` `RenderImage`.
pub fn folder(key: &str, dark: bool, small: bool, pixels: u32) -> Option<Arc<RenderImage>> {
    let data = folder_bytes(key, dark, small)?;
    Some(rasterize_compiled(data, pixels, pixels))
}

/// Rasterize a named compiled drawing (such as intro artwork) at exact size.
pub fn named(name: &str, width: u32, height: u32) -> Arc<RenderImage> {
    rasterize_compiled(named_bytes(name), width, height)
}

/// Replay a compiled vector command stream into a GPUI `RenderImage`.
pub fn rasterize_compiled(data: &[u8], width: u32, height: u32) -> Arc<RenderImage> {
    let (width, height) = (width.max(1), height.max(1));
    let mut buf = bitmap(data, width as usize, height as usize);
    for pixel in buf.as_chunks_mut::<4>().0 {
        gpui::swap_rgba_pa_to_bgra(pixel);
    }
    let frame = ::image::Frame::new(
        ::image::RgbaImage::from_raw(width, height, buf).expect("buffer matches dimensions"),
    );
    Arc::new(RenderImage::new(smallvec::smallvec![frame]))
}

/// The same as raw pixels, red first and multiplied by their transparency.
pub fn bitmap(data: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut buf = vec![0u8; w * h * 4];
    unsafe {
        let space = CGColorSpaceCreateWithName(kCGColorSpaceSRGB);
        let ctx = CGBitmapContextCreate(
            buf.as_mut_ptr().cast(),
            w,
            h,
            8,
            w * 4,
            space,
            K_CG_IMAGE_ALPHA_PREMULTIPLIED_LAST,
        );
        if !ctx.is_null() {
            CGContextSetShouldAntialias(ctx, true);
            CGContextSetAllowsAntialiasing(ctx, true);
            replay(ctx, space, data, w as f64, h as f64);
            CGContextRelease(ctx);
        }
        CGColorSpaceRelease(space);
    }
    buf
}

struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}
impl<'a> Reader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }
    fn u8(&mut self) -> Option<u8> {
        let v = *self.data.get(self.pos)?;
        self.pos += 1;
        Some(v)
    }
    fn u16(&mut self) -> u16 {
        let b = [self.data[self.pos], self.data[self.pos + 1]];
        self.pos += 2;
        u16::from_le_bytes(b)
    }
    fn f32(&mut self) -> f64 {
        let b = [
            self.data[self.pos],
            self.data[self.pos + 1],
            self.data[self.pos + 2],
            self.data[self.pos + 3],
        ];
        self.pos += 4;
        f64::from(f32::from_le_bytes(b))
    }
    fn rgb(&mut self) -> [f64; 3] {
        let r = f64::from(self.data[self.pos]) / 255.;
        let g = f64::from(self.data[self.pos + 1]) / 255.;
        let b = f64::from(self.data[self.pos + 2]) / 255.;
        self.pos += 3;
        [r, g, b]
    }
    fn transform(&mut self) -> CGAffineTransform {
        CGAffineTransform {
            a: self.f32(),
            b: self.f32(),
            c: self.f32(),
            d: self.f32(),
            tx: self.f32(),
            ty: self.f32(),
        }
    }
    fn stops(&mut self, opacity: f64) -> (Vec<f64>, Vec<f64>) {
        let count = usize::from(self.u16());
        let mut locs = Vec::with_capacity(count);
        let mut comps = Vec::with_capacity(count * 4);
        for _ in 0..count {
            locs.push(self.f32());
            let [r, g, b] = self.rgb();
            let a = self.f32() * opacity;
            comps.extend_from_slice(&[r, g, b, a]);
        }
        (locs, comps)
    }
    unsafe fn path(&mut self) -> CGMutablePathRef {
        let path = unsafe { CGPathCreateMutable() };
        let count = usize::from(self.u16());
        for _ in 0..count {
            match self.u8().unwrap_or(4) {
                0 => {
                    let (x, y) = (self.f32(), self.f32());
                    unsafe { CGPathMoveToPoint(path, std::ptr::null(), x, y) };
                }
                1 => {
                    let (x, y) = (self.f32(), self.f32());
                    unsafe { CGPathAddLineToPoint(path, std::ptr::null(), x, y) };
                }
                2 => {
                    let (x1, y1, x, y) = (self.f32(), self.f32(), self.f32(), self.f32());
                    unsafe { CGPathAddQuadCurveToPoint(path, std::ptr::null(), x1, y1, x, y) };
                }
                3 => {
                    let (x1, y1, x2, y2, x, y) = (
                        self.f32(),
                        self.f32(),
                        self.f32(),
                        self.f32(),
                        self.f32(),
                        self.f32(),
                    );
                    unsafe {
                        CGPathAddCurveToPoint(path, std::ptr::null(), x1, y1, x2, y2, x, y);
                    }
                }
                _ => unsafe { CGPathCloseSubpath(path) },
            }
        }
        path
    }
}

enum FillOp {
    None,
    Solid {
        rule: u8,
        rgb: [f64; 3],
        a: f64,
    },
    Linear {
        rule: u8,
        p1: CGPoint,
        p2: CGPoint,
        tf: CGAffineTransform,
        locs: Vec<f64>,
        comps: Vec<f64>,
    },
    Radial {
        rule: u8,
        f: CGPoint,
        fr: f64,
        c: CGPoint,
        r: f64,
        tf: CGAffineTransform,
        locs: Vec<f64>,
        comps: Vec<f64>,
    },
}

struct StrokeOp {
    rgb: [f64; 3],
    a: f64,
    width: f64,
    join: i32,
    cap: i32,
    miter: f64,
    dash_offset: f64,
    dashes: Vec<f64>,
}

unsafe fn replay(ctx: CGContextRef, space: CGColorSpaceRef, data: &[u8], width: f64, height: f64) {
    let mut r = Reader::new(data);
    let vw = r.f32().max(1e-6);
    let vh = r.f32().max(1e-6);
    unsafe {
        CGContextTranslateCTM(ctx, 0., height);
        CGContextScaleCTM(ctx, width / vw, -(height / vh));
    }
    while let Some(op) = r.u8() {
        match op {
            OP_PUSH_TRANSFORM => {
                let tf = r.transform();
                unsafe {
                    CGContextSaveGState(ctx);
                    CGContextConcatCTM(ctx, tf);
                }
            }
            OP_POP_TRANSFORM | OP_POP_CLIP => unsafe { CGContextRestoreGState(ctx) },
            OP_PUSH_LAYER => {
                let opacity = r.f32();
                unsafe {
                    CGContextSaveGState(ctx);
                    CGContextSetAlpha(ctx, opacity);
                    CGContextBeginTransparencyLayer(ctx, std::ptr::null());
                }
            }
            OP_POP_LAYER => unsafe {
                CGContextEndTransparencyLayer(ctx);
                CGContextRestoreGState(ctx);
            },
            OP_PUSH_CLIP => {
                let count = usize::from(r.u16());
                unsafe { CGContextSaveGState(ctx) };
                for _ in 0..count {
                    let tf = r.transform();
                    let rule = r.u8().unwrap_or(0);
                    let path = unsafe { r.path() };
                    unsafe {
                        CGContextSaveGState(ctx);
                        CGContextConcatCTM(ctx, tf);
                        CGContextAddPath(ctx, path);
                        CGContextRestoreGState(ctx);
                        if rule == 1 {
                            CGContextEOClip(ctx);
                        } else {
                            CGContextClip(ctx);
                        }
                        CGPathRelease(path);
                    }
                }
            }
            OP_DRAW_PATH => {
                let paint_order = r.u8().unwrap_or(0);
                let path = unsafe { r.path() };
                let fill = read_fill(&mut r);
                let stroke = read_stroke(&mut r);
                unsafe {
                    if paint_order == 1 {
                        if let Some(s) = &stroke {
                            paint_stroke(ctx, path, s);
                        }
                        paint_fill(ctx, space, path, &fill);
                    } else {
                        paint_fill(ctx, space, path, &fill);
                        if let Some(s) = &stroke {
                            paint_stroke(ctx, path, s);
                        }
                    }
                    CGPathRelease(path);
                }
            }
            _ => break,
        }
    }
}

fn read_fill(r: &mut Reader<'_>) -> FillOp {
    match r.u8().unwrap_or(0) {
        1 => FillOp::Solid {
            rule: r.u8().unwrap_or(0),
            rgb: r.rgb(),
            a: r.f32(),
        },
        2 => {
            let rule = r.u8().unwrap_or(0);
            let opacity = r.f32();
            let p1 = CGPoint {
                x: r.f32(),
                y: r.f32(),
            };
            let p2 = CGPoint {
                x: r.f32(),
                y: r.f32(),
            };
            let tf = r.transform();
            let (locs, comps) = r.stops(opacity);
            FillOp::Linear {
                rule,
                p1,
                p2,
                tf,
                locs,
                comps,
            }
        }
        3 => {
            let rule = r.u8().unwrap_or(0);
            let opacity = r.f32();
            let f = CGPoint {
                x: r.f32(),
                y: r.f32(),
            };
            let fr = r.f32();
            let c = CGPoint {
                x: r.f32(),
                y: r.f32(),
            };
            let rad = r.f32();
            let tf = r.transform();
            let (locs, comps) = r.stops(opacity);
            FillOp::Radial {
                rule,
                f,
                fr,
                c,
                r: rad,
                tf,
                locs,
                comps,
            }
        }
        _ => FillOp::None,
    }
}

fn read_stroke(r: &mut Reader<'_>) -> Option<StrokeOp> {
    if r.u8().unwrap_or(0) != 1 {
        return None;
    }
    let rgb = r.rgb();
    let a = r.f32();
    let width = r.f32();
    let join = i32::from(r.u8().unwrap_or(0));
    let cap = i32::from(r.u8().unwrap_or(0));
    let miter = r.f32();
    let dash_offset = r.f32();
    let count = usize::from(r.u16());
    let mut dashes = Vec::with_capacity(count);
    for _ in 0..count {
        dashes.push(r.f32());
    }
    Some(StrokeOp {
        rgb,
        a,
        width,
        join,
        cap,
        miter,
        dash_offset,
        dashes,
    })
}

unsafe fn paint_fill(ctx: CGContextRef, space: CGColorSpaceRef, path: CGPathRef, fill: &FillOp) {
    match fill {
        FillOp::None => {}
        FillOp::Solid {
            rule,
            rgb: [r, g, b],
            a,
        } => unsafe {
            CGContextSetRGBFillColor(ctx, *r, *g, *b, *a);
            CGContextAddPath(ctx, path);
            if *rule == 1 {
                CGContextEOFillPath(ctx);
            } else {
                CGContextFillPath(ctx);
            }
        },
        FillOp::Linear {
            rule,
            p1,
            p2,
            tf,
            locs,
            comps,
        } => unsafe {
            let grad =
                CGGradientCreateWithColorComponents(space, comps.as_ptr(), locs.as_ptr(), locs.len());
            if !grad.is_null() {
                CGContextSaveGState(ctx);
                CGContextAddPath(ctx, path);
                if *rule == 1 {
                    CGContextEOClip(ctx);
                } else {
                    CGContextClip(ctx);
                }
                CGContextConcatCTM(ctx, *tf);
                CGContextDrawLinearGradient(ctx, grad, *p1, *p2, K_CG_GRADIENT_EXTEND);
                CGContextRestoreGState(ctx);
                CGGradientRelease(grad);
            }
        },
        FillOp::Radial {
            rule,
            f,
            fr,
            c,
            r,
            tf,
            locs,
            comps,
        } => unsafe {
            let grad =
                CGGradientCreateWithColorComponents(space, comps.as_ptr(), locs.as_ptr(), locs.len());
            if !grad.is_null() {
                CGContextSaveGState(ctx);
                CGContextAddPath(ctx, path);
                if *rule == 1 {
                    CGContextEOClip(ctx);
                } else {
                    CGContextClip(ctx);
                }
                CGContextConcatCTM(ctx, *tf);
                CGContextDrawRadialGradient(ctx, grad, *f, *fr, *c, *r, K_CG_GRADIENT_EXTEND);
                CGContextRestoreGState(ctx);
                CGGradientRelease(grad);
            }
        },
    }
}

unsafe fn paint_stroke(ctx: CGContextRef, path: CGPathRef, s: &StrokeOp) {
    unsafe {
        CGContextSetRGBStrokeColor(ctx, s.rgb[0], s.rgb[1], s.rgb[2], s.a);
        CGContextSetLineWidth(ctx, s.width);
        CGContextSetLineJoin(ctx, s.join);
        CGContextSetLineCap(ctx, s.cap);
        CGContextSetMiterLimit(ctx, s.miter);
        if s.dashes.is_empty() {
            CGContextSetLineDash(ctx, 0., std::ptr::null(), 0);
        } else {
            CGContextSetLineDash(ctx, s.dash_offset, s.dashes.as_ptr(), s.dashes.len());
        }
        CGContextAddPath(ctx, path);
        CGContextStrokePath(ctx);
    }
}
