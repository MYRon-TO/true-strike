//! Presentation only: the caller determines request/result association. A
//! retained result never gets a colored badge, even when it was a pass.
use super::{
    super::texts::workpiece,
    controls::{FIELD, GROUP, number},
    *,
};
use iced::{
    Element, Fill,
    widget::{column, image, row},
};
use std::sync::LazyLock;

#[derive(Clone, Copy)]
pub enum Verdict<'a> {
    Pass,
    Fail,
    NoVerdict(&'a str),
}

impl Verdict<'_> {
    fn label(self) -> &'static str {
        match self {
            Self::Pass => workpiece::PASS,
            Self::Fail => workpiece::FAIL,
            Self::NoVerdict(_) => workpiece::NO_VERDICT,
        }
    }
}

fn identity<'a, M: 'a>(scope: &str, id: Option<u64>) -> Element<'a, M> {
    row![body(scope)]
        .push(id.map(|n| number(format!("#{n}"))))
        .spacing(GROUP)
        .into()
}

/// Never synthesize an inspection number for a rejected request.
pub fn badge<'a, M: 'a>(scope: &str, id: Option<u64>, verdict: Verdict<'_>) -> Element<'a, M> {
    static PASS: LazyLock<image::Handle> = LazyLock::new(|| mark(Verdict::Pass, SUCCESS));
    static FAIL: LazyLock<image::Handle> = LazyLock::new(|| mark(Verdict::Fail, DANGER));
    static WARN: LazyLock<image::Handle> = LazyLock::new(|| mark(Verdict::NoVerdict(""), WARNING));
    let (icon, ink, surface) = match verdict {
        Verdict::Pass => (&PASS, SUCCESS, SUCCESS_SURFACE),
        Verdict::Fail => (&FAIL, DANGER, DANGER_SURFACE),
        Verdict::NoVerdict(_) => (&WARN, WARNING, WARNING_SURFACE),
    };
    let mut lines =
        column![page_title(verdict.label()).color(ink), identity(scope, id)].spacing(FIELD);
    if let Verdict::NoVerdict(reason) = verdict {
        lines = lines.push(body(reason).color(ink));
    }
    container(row![image((**icon).clone()).width(32).height(32), lines].spacing(16))
        .width(Fill)
        .padding(controls::PANEL_PADDING)
        .style(move |_| container::Style {
            background: Some(surface.into()),
            border: Border::default().rounded(INSET_RADIUS),
            ..Default::default()
        })
        .into()
}

// Rasterize the three 32 px marks once at 3×, independent of emoji fonts,
// platform glyph coverage and the optional iced canvas/svg features.
fn mark(verdict: Verdict<'_>, ink: Color) -> image::Handle {
    const SIDE: u32 = 96;
    let mut pixels = Vec::with_capacity((SIDE * SIDE * 4) as usize);
    for y in 0..SIDE {
        for x in 0..SIDE {
            let x = (x as f32 + 0.5) / 3.0 - 16.0;
            let y = (y as f32 + 0.5) / 3.0 - 16.0;
            let stroke = |ax: f32, ay: f32, bx: f32, by: f32| {
                let (dx, dy) = (bx - ax, by - ay);
                let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0., 1.);
                (x - ax - t * dx).hypot(y - ay - t * dy) <= 1.4
            };
            let circle = (x.hypot(y) - 14.5).abs() <= 1.4;
            let painted = match verdict {
                Verdict::Pass => circle || stroke(-8., 0., -2., 6.) || stroke(-2., 6., 8., -6.),
                Verdict::Fail => circle || stroke(-7., -7., 7., 7.) || stroke(7., -7., -7., 7.),
                Verdict::NoVerdict(_) => {
                    stroke(0., -14., 14., 12.)
                        || stroke(0., -14., -14., 12.)
                        || stroke(-14., 12., 14., 12.)
                        || stroke(0., -5., 0., 3.)
                        || stroke(0., 7., 0., 8.)
                }
            };
            pixels.extend(if painted { ink.into_rgba8() } else { [0; 4] });
        }
    }
    image::Handle::from_rgba(SIDE, SIDE, pixels)
}
