//! ZYD's `SettingsSection` — the kit's section structure with a Win11-aware card fill.
//!
//! The pinned anomaly-rune-ui builds section cards through `surface::apply` with
//! `SurfaceLevel::Card`'s fill — hardcoded in the library (a lifted charcoal capsule in
//! dark), so the «Windows 11 Style» palette cannot re-tint them through kit tokens. The
//! kit's own public seam is `surface::apply_fill` («apply over a custom fill»): this
//! module rebuilds the section around it. On the standard palette the fill is exactly
//! `SurfaceLevel::Card.fill`, so rendering is identical to the kit's section; with the
//! Win11 kit active the card takes [`win11::card_fill`] — a lifted capsule that reads on
//! the material. Row, divider, corner, header and caption geometry mirrors
//! `SettingsSection`/`SettingsCard` pinned to anomaly-rune-ui 9be2d33 (`card_divider` is
//! `pub(crate)`, so the hairline is replicated verbatim).
//!
//! Same-name shadowing: views.rs imports THIS `SettingsSection` instead of the kit's, so
//! every existing call site (`SettingsSection::new(...).row(...).build(p)`) stays as is.

use crate::win11;
use anomaly_rune_ui::{Paint, SurfaceLevel, surface};
use rune::{Color, El, col, el};

/// A titled card of rows — the kit's `SettingsSection` API over a Win11-aware card.
pub struct SettingsSection {
    key: String,
    title: String,
    caption: Option<String>,
    accessory: Option<El>,
    rows: Vec<El>,
    below: Vec<El>,
}

impl SettingsSection {
    pub fn new(key: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            title: title.into(),
            caption: None,
            accessory: None,
            rows: Vec::new(),
            below: Vec::new(),
        }
    }

    /// An accessory (a caption or a small control) on the label's line, ending where the
    /// rows' controls do.
    pub fn accessory(mut self, accessory: El) -> Self {
        self.accessory = Some(accessory);
        self
    }

    /// Quiet copy on the label's line (painted inside [`Self::build`]).
    pub fn caption(mut self, copy: impl Into<String>) -> Self {
        self.caption = Some(copy.into());
        self
    }

    pub fn row(mut self, row: El) -> Self {
        self.rows.push(row);
        self
    }

    pub fn rows(mut self, rows: impl IntoIterator<Item = El>) -> Self {
        self.rows.extend(rows);
        self
    }

    /// Free content under the card, on the card edge (a note, a preview).
    pub fn below(mut self, content: El) -> Self {
        self.below.push(content);
        self
    }

    pub fn build(self, p: Paint) -> El {
        let accessory =
            self.accessory.or_else(|| self.caption.map(|copy| anomaly_rune_ui::settings::caption(p, copy)));
        col()
            .key(self.key)
            .gap(p.m.label_gap)
            .child(anomaly_rune_ui::settings::section_header(p, &self.title, accessory))
            .child(card(p, self.rows))
            .children(self.below)
    }
}

/// [`SettingsCard::build`]'s structure: one capsule of rows with edge-to-edge hairlines,
/// rows reaching the capsule's corners. The capsule's fill is [`win11::card_fill`] while
/// the Win11 kit is active and the kit's own `SurfaceLevel::Card` capsule otherwise —
/// byte-identical rendering on the standard palette.
fn card(p: Paint, rows: Vec<El>) -> El {
    let radius = p.m.radii.lg;
    let last = rows.len().saturating_sub(1);
    let fill = if win11::is_active(&p) {
        win11::card_fill(p.dark())
    } else {
        SurfaceLevel::Card.fill(p)
    };
    let mut el = surface::apply_fill(col().key("card"), p, SurfaceLevel::Card, radius, fill);
    for (index, row) in rows.into_iter().enumerate() {
        if index > 0 {
            el = el.child(divider(p, format!("sep{index}")));
        }
        let top = if index == 0 { radius } else { 0.0 };
        let bottom = if index == last { radius } else { 0.0 };
        el = el.child(row.corners([top, top, bottom, bottom]).continuous_corners());
    }
    el
}

/// The kit's `card_divider` (`pub(crate)`) replicated verbatim: a hairline between rows,
/// a whisper of white in dark, of black in light (DIVIDER_ALPHA = 0.06).
fn divider(p: Paint, key: String) -> El {
    let ink = if p.dark() { Color::WHITE.alpha(0.06) } else { Color::BLACK.alpha(0.06) };
    el().key(key).h(p.hair).fill(ink).a11y_hidden()
}