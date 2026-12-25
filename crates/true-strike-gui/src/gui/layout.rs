//! Presentation only. Panel drafts and business messages belong to the caller.
mod divider;
mod shield;
#[cfg(test)]
mod tests;
mod view;

pub(super) use shield::shield;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Feedback,
    Observation,
    Channels,
    Stages,
    Decision,
}

use Panel::*;
const ORDER: [Panel; 5] = [Feedback, Observation, Channels, Stages, Decision];
const MIN: f32 = 256.0;
const RAIL: f32 = 64.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Expanded,
    Collapsed,
    Hidden,
}
use Visibility::*;

#[derive(Debug, Clone, Copy)]
pub enum Message {
    OpenBase(Panel),
    OpenOverlay(Panel),
    Collapse(Panel),
    Close(Panel),
    Maximize(Panel),
    Restore,
    Resize {
        left: Panel,
        right: Panel,
        width: f32,
        delta: f32,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct State {
    base: [Visibility; 5],
    // Relative shares of the space above the expanded minimum. Rails keep
    // their previous share so a temporary collapse does not reset the split.
    shares: [f32; 5],
    // Back to front. Lifting an existing Base panel reserves its exact space.
    overlays: Vec<(Panel, Visibility)>,
    maximized: Option<Panel>,
    touch: bool,
}

impl Default for State {
    fn default() -> Self {
        Self {
            base: [Expanded, Expanded, Hidden, Expanded, Hidden],
            shares: [1.0; 5],
            overlays: Vec::new(),
            maximized: None,
            touch: false,
        }
    }
}

impl State {
    /// Enlarge both the controls and the space allocated to them without
    /// resetting the user's panel choices or split proportions.
    pub fn set_touch_mode(&mut self, touch: bool) {
        self.touch = touch;
    }

    fn target(&self) -> f32 {
        if self.touch { 44.0 } else { 32.0 }
    }

    fn panel_min(&self) -> f32 {
        if self.touch { 320.0 } else { MIN }
    }

    fn rail(&self) -> f32 {
        if self.touch { 80.0 } else { RAIL }
    }

    fn overlay(&self, panel: Panel) -> Option<Visibility> {
        self.overlays
            .iter()
            .find(|(p, _)| *p == panel)
            .map(|(_, v)| *v)
    }

    pub fn visibility(&self, panel: Panel) -> Visibility {
        self.overlay(panel).unwrap_or(self.base[panel as usize])
    }

    pub(super) fn reveal_observation(&mut self) {
        if self.maximized != Some(Observation) {
            self.update(Message::OpenBase(Observation));
        }
    }

    pub fn update(&mut self, message: Message) {
        use Message::*;
        match message {
            Restore => self.maximized = None,
            Maximize(panel) if self.visibility(panel) == Expanded => self.maximized = Some(panel),
            OpenOverlay(panel) if panel != Observation => {
                self.maximized = None;
                self.overlays.retain(|(p, _)| *p != panel);
                self.overlays.push((panel, Expanded));
            }
            OpenBase(panel) | Close(panel) => {
                self.maximized = None;
                self.overlays.retain(|(p, _)| *p != panel);
                self.base[panel as usize] = if matches!(message, Close(_)) {
                    Hidden
                } else {
                    Expanded
                };
            }
            Collapse(panel) if self.visibility(panel) == Expanded => {
                self.maximized = None;
                if let Some((_, v)) = self.overlays.iter_mut().find(|(p, _)| *p == panel) {
                    *v = Collapsed;
                } else {
                    self.base[panel as usize] = Collapsed;
                }
            }
            Resize {
                left,
                right,
                width,
                delta,
            } if self.maximized.is_none() => {
                self.resize(left, right, width, delta);
            }
            _ => {}
        }
    }

    fn base_panels(&self) -> impl Iterator<Item = Panel> + '_ {
        ORDER
            .into_iter()
            .filter(|&p| self.base[p as usize] != Hidden)
    }

    fn minimum(&self) -> f32 {
        let mut widths = self.base_panels().map(|p| {
            if self.base[p as usize] == Expanded {
                self.panel_min()
            } else {
                self.rail()
            }
        });
        widths.next().unwrap_or_default() + widths.map(|w| self.target() + w).sum::<f32>()
    }

    fn unit(&self, width: f32) -> f32 {
        let total: f32 = self
            .base_panels()
            .filter(|&p| self.base[p as usize] == Expanded)
            .map(|p| self.shares[p as usize])
            .sum();
        if total > 0.0 {
            (width - self.minimum()).max(0.0) / total
        } else {
            0.0
        }
    }

    fn base_width(&self, panel: Panel, width: f32) -> f32 {
        match self.base[panel as usize] {
            Expanded => self.panel_min() + self.shares[panel as usize] * self.unit(width),
            Collapsed => self.rail(),
            Hidden => 0.0,
        }
    }

    fn resizable(&self, panel: Panel) -> bool {
        self.base[panel as usize] == Expanded && self.overlay(panel).is_none()
    }

    // Rails stay fixed-width when the expanded panels on either side resize.
    fn split_before(&self, panel: Panel) -> Option<(Panel, Panel)> {
        let (before, after) = ORDER.split_at(panel as usize);
        let left = before.iter().rev().find(|&&p| self.resizable(p))?;
        let right = after.iter().find(|&&p| self.resizable(p))?;
        Some((*left, *right))
    }

    fn resize(&mut self, left: Panel, right: Panel, width: f32, delta: f32) {
        // Queued movement after a collapse must not resize the next pair.
        if !self.resizable(left) || !self.resizable(right) || delta == 0.0 {
            return;
        }
        let shrinking = if delta < 0.0 { left } else { right };
        let unit = self.unit(width);
        if self.base_width(shrinking, width) - delta.abs() <= self.panel_min() {
            self.base[shrinking as usize] = Collapsed;
        } else {
            self.shares[left as usize] += delta / unit;
            self.shares[right as usize] -= delta / unit;
        }
    }
}
