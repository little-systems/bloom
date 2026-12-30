//! Sticky Notes widget: a warm note sheet on the widget card that becomes an inline editor when
//! clicked. Text wraps to the sheet width and is stored in `WidgetInstance::state` as
//! `{ "text": "..." }`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::geometry::Rect;
use crate::layout::WidgetSize;
use crate::paint::{fill_round, stroke_round, text, text_width, Align, Color};
use crate::registry::WidgetPaintCtx;
use crate::text_edit::{TextEdit, TextTarget};
use crate::theme::Palette;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotesState {
    #[serde(default)]
    pub text: String,
}

impl NotesState {
    pub fn from_value(value: &Value) -> Self {
        serde_json::from_value(value.clone()).unwrap_or_default()
    }

    pub fn to_value(&self) -> Value {
        if self.text.is_empty() {
            Value::Null
        } else {
            serde_json::to_value(self).unwrap_or(Value::Null)
        }
    }
}

struct Sheet {
    rect: Rect,
    text_size: f32,
    line_height: f32,
    pad: f32,
}

fn sheet_for(size: WidgetSize) -> Sheet {
    match size {
        WidgetSize::Square => Sheet {
            rect: Rect::new(10.0, 10.0, 180.0, 180.0),
            text_size: 13.5,
            line_height: 18.5,
            pad: 16.0,
        },
        WidgetSize::Tile => Sheet {
            rect: Rect::new(18.0, 10.0, 376.0, 180.0),
            text_size: 15.0,
            line_height: 20.5,
            pad: 18.0,
        },
    }
}

fn sheet_colors(palette: Palette) -> (Color, Color) {
    if palette.dark {
        (
            Color::rgb(0.98, 0.82, 0.36).fade(0.24),
            Color::rgb(1.0, 0.90, 0.60).fade(0.18),
        )
    } else {
        (
            Color::rgb(0.99, 0.90, 0.52).fade(0.88),
            Color::rgb(0.55, 0.38, 0.02).fade(0.12),
        )
    }
}

struct WrappedLine {
    chars: Vec<char>,
    /// Global character index of the first character on this line.
    start: usize,
}

/// Greedy word-ish wrap that keeps a global char index for caret placement.
fn wrap_chars(
    dw: &IDWriteFactory,
    chars: &[char],
    size: f32,
    weight: u16,
    max_width: f32,
) -> Vec<WrappedLine> {
    let mut lines = Vec::new();
    let mut cursor = 0usize;
    if chars.is_empty() {
        lines.push(WrappedLine {
            chars: Vec::new(),
            start: 0,
        });
        return lines;
    }
    while cursor < chars.len() {
        // Find the end of this paragraph (explicit newline) without consuming the newline.
        let mut para_end = cursor;
        while para_end < chars.len() && chars[para_end] != '\n' {
            para_end += 1;
        }
        let para = &chars[cursor..para_end];
        if para.is_empty() {
            lines.push(WrappedLine {
                chars: Vec::new(),
                start: cursor,
            });
        } else {
            let mut start = 0usize;
            while start < para.len() {
                let mut low = 1usize;
                let mut high = para.len() - start;
                let mut best = 1usize;
                // Binary search the longest prefix that fits.
                while low <= high {
                    let mid = (low + high) / 2;
                    let prefix: String = para[start..start + mid].iter().collect();
                    if text_width(dw, &prefix, size, weight) <= max_width {
                        best = mid;
                        low = mid + 1;
                    } else {
                        high = mid - 1;
                    }
                }
                let remaining = &para[start..];
                let mut take = best.min(remaining.len());
                if take < remaining.len() {
                    // Prefer breaking after the last space in the fitting prefix.
                    if let Some(space) = remaining[..take].iter().rposition(|ch| *ch == ' ') {
                        if space > 0 {
                            take = space + 1;
                        }
                    }
                }
                lines.push(WrappedLine {
                    chars: remaining[..take].to_vec(),
                    start: cursor + start,
                });
                start += take;
            }
        }
        if para_end == chars.len() {
            if chars.last() == Some(&'\n') {
                lines.push(WrappedLine {
                    chars: Vec::new(),
                    start: chars.len(),
                });
            }
            break;
        }
        cursor = para_end + 1; // skip the explicit newline
    }
    lines
}

fn caret_position(
    dw: &IDWriteFactory,
    edit: &TextEdit,
    lines: &[WrappedLine],
    x0: f32,
    text_size: f32,
) -> (f32, usize) {
    let cursor = edit.cursor.min(edit.chars.len());
    let mut line_index = lines.len().saturating_sub(1);
    for (index, line) in lines.iter().enumerate() {
        let end = line.start + line.chars.len();
        if cursor <= end {
            // At an explicit newline boundary keep the caret at the end of the earlier line.
            let next_starts_after = lines.get(index + 1).is_none_or(|next| next.start > end);
            if cursor < end || next_starts_after {
                line_index = index;
                break;
            }
        }
    }
    let line = &lines[line_index];
    let offset = cursor.saturating_sub(line.start).min(line.chars.len());
    let prefix: String = line.chars[..offset].iter().collect();
    let x = x0 + text_width(dw, &prefix, text_size, 500);
    (x, line_index)
}

/// True when a host-client point (already mapped into design space) is on the note sheet.
pub fn hit_notes(size: WidgetSize, x: f32, y: f32) -> bool {
    let sheet = sheet_for(size);
    sheet.rect.contains(x, y)
}

pub fn paint(ctx: &WidgetPaintCtx) {
    let palette = Palette::from_settings(ctx.settings);
    let state = NotesState::from_value(ctx.state);
    let sheet = sheet_for(ctx.size);
    let (fill, border) = sheet_colors(palette);
    fill_round(
        ctx.dc,
        sheet.rect.x,
        sheet.rect.y,
        sheet.rect.w,
        sheet.rect.h,
        18.0,
        fill,
    );
    stroke_round(
        ctx.dc,
        sheet.rect.x,
        sheet.rect.y,
        sheet.rect.w,
        sheet.rect.h,
        18.0,
        1.0,
        border,
    );
    let x0 = sheet.rect.x + sheet.pad;
    let y0 = sheet.rect.y + sheet.pad;
    let text_w = sheet.rect.w - sheet.pad * 2.0;
    let text_h = sheet.rect.h - sheet.pad * 2.0;
    let max_lines = ((text_h / sheet.line_height).floor() as usize).max(1);
    let editing = ctx
        .edit
        .filter(|edit| edit.target == TextTarget::Notes)
        .map(|edit| {
            (
                edit,
                wrap_chars(ctx.dw, &edit.chars, sheet.text_size, 500, text_w),
            )
        });

    if let Some((edit, lines)) = &editing {
        let (caret_x, caret_line) = caret_position(ctx.dw, edit, lines, x0, sheet.text_size);
        let first_line = (caret_line + 1).saturating_sub(max_lines);
        for (visible_index, line) in lines.iter().skip(first_line).take(max_lines).enumerate() {
            let line_text: String = line.chars.iter().collect();
            let y = y0 + visible_index as f32 * sheet.line_height;
            text(
                ctx.dc,
                ctx.dw,
                &line_text,
                x0,
                y,
                text_w,
                sheet.line_height,
                sheet.text_size,
                500,
                palette.ink(0.94),
                Align::Left,
            );
        }
        if caret_line >= first_line && caret_line - first_line < max_lines {
            let y = y0 + (caret_line - first_line) as f32 * sheet.line_height;
            let caret_h = sheet.text_size * 1.15;
            fill_round(
                ctx.dc,
                caret_x.clamp(x0, x0 + text_w),
                y + (sheet.line_height - caret_h) / 2.0,
                1.7,
                caret_h,
                0.85,
                palette.ink(0.9),
            );
        }
        return;
    }

    if state.text.trim().is_empty() {
        text(
            ctx.dc,
            ctx.dw,
            "Click to write a note…",
            x0,
            y0,
            text_w,
            sheet.line_height,
            sheet.text_size - 0.5,
            500,
            palette.muted(),
            Align::Left,
        );
        return;
    }
    let chars: Vec<char> = state.text.chars().collect();
    let lines = wrap_chars(ctx.dw, &chars, sheet.text_size, 500, text_w);
    for (index, line) in lines.iter().take(max_lines).enumerate() {
        let line_text: String = line.chars.iter().collect();
        let y = y0 + index as f32 * sheet.line_height;
        text(
            ctx.dc,
            ctx.dw,
            &line_text,
            x0,
            y,
            text_w,
            sheet.line_height,
            sheet.text_size,
            500,
            palette.ink(0.94),
            Align::Left,
        );
    }
}

/// Preview/ghost helpers use the same sticky palette so the library card reads like a note.
pub fn sheet_fill(palette: Palette) -> Color {
    sheet_colors(palette).0
}

pub fn sheet_border(palette: Palette) -> Color {
    sheet_colors(palette).1
}
