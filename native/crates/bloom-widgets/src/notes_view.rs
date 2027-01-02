//! Notes widget: a clean, theme-native quick note on the widget card that becomes an inline
//! editor when clicked. Text wraps to the card width and is stored in `WidgetInstance::state` as
//! `{ "text": "..." }`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::layout::WidgetSize;
use crate::paint::{fill_round, line, text, text_width, Align};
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

struct Layout {
    width: f32,
    pad: f32,
    header_y: f32,
    divider_y: f32,
    body_y: f32,
    text_size: f32,
    line_height: f32,
}

fn layout_for(size: WidgetSize) -> Layout {
    match size {
        WidgetSize::Square => Layout {
            width: 200.0,
            pad: 18.0,
            header_y: 13.0,
            divider_y: 31.0,
            body_y: 39.0,
            text_size: 14.0,
            line_height: 19.5,
        },
        WidgetSize::Tile => Layout {
            width: 412.0,
            pad: 22.0,
            header_y: 13.0,
            divider_y: 31.0,
            body_y: 39.0,
            text_size: 15.5,
            line_height: 21.5,
        },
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

/// True when a host-client point (already mapped into design space) is on the note card.
pub fn hit_notes(_size: WidgetSize, x: f32, y: f32) -> bool {
    (0.0..200.0).contains(&y) && (0.0..412.0).contains(&x)
}

/// Maps a click on the note body to the nearest character offset in `text`.
pub fn caret_from_point(
    dw: &IDWriteFactory,
    size: WidgetSize,
    text: &str,
    x: f32,
    y: f32,
) -> usize {
    let layout = layout_for(size);
    let chars: Vec<char> = text.chars().collect();
    let max_width = layout.width - layout.pad * 2.0;
    let lines = wrap_chars(dw, &chars, layout.text_size, 500, max_width);
    let line_index = ((y - layout.body_y) / layout.line_height).floor().max(0.0) as usize;
    if line_index >= lines.len() {
        return chars.len();
    }
    let line = &lines[line_index];
    let target_x = x - layout.pad;
    let mut best_offset = 0usize;
    let mut best_distance = f32::INFINITY;
    for offset in 0..=line.chars.len() {
        let prefix: String = line.chars[..offset].iter().collect();
        let width = text_width(dw, &prefix, layout.text_size, 500);
        let distance = (width - target_x).abs();
        if distance < best_distance {
            best_distance = distance;
            best_offset = offset;
        }
    }
    (line.start + best_offset).min(chars.len())
}

fn paint_header(ctx: &WidgetPaintCtx, palette: Palette, layout: &Layout, editing: bool) {
    text(
        ctx.dc,
        ctx.dw,
        ctx.settings
            .strings
            .widget_name(crate::layout::WidgetKind::Notes, "Notes"),
        layout.pad,
        layout.header_y,
        110.0,
        16.0,
        9.5,
        600,
        palette.ink(if editing { 0.62 } else { 0.46 }),
        Align::Left,
    );
    line(
        ctx.dc,
        ctx.gfx,
        layout.pad,
        layout.divider_y,
        layout.width - layout.pad,
        layout.divider_y,
        1.0,
        palette.ink(if editing { 0.14 } else { 0.08 }),
    );
}

pub fn paint(ctx: &WidgetPaintCtx) {
    let palette = Palette::from_settings(ctx.settings);
    let state = NotesState::from_value(ctx.state);
    let layout = layout_for(ctx.size);
    let x0 = layout.pad;
    let y0 = layout.body_y;
    let text_w = layout.width - layout.pad * 2.0;
    let text_h = 200.0 - layout.body_y - layout.pad;
    let max_lines = ((text_h / layout.line_height).floor() as usize).max(1);
    let editing = ctx
        .edit
        .filter(|edit| edit.target == TextTarget::Notes)
        .map(|edit| {
            (
                edit,
                wrap_chars(ctx.dw, &edit.chars, layout.text_size, 500, text_w),
            )
        });
    paint_header(ctx, palette, &layout, editing.is_some());

    if let Some((edit, lines)) = &editing {
        let (caret_x, caret_line) = caret_position(ctx.dw, edit, lines, x0, layout.text_size);
        let first_line = (caret_line + 1).saturating_sub(max_lines);
        for (visible_index, line) in lines.iter().skip(first_line).take(max_lines).enumerate() {
            let line_text: String = line.chars.iter().collect();
            let y = y0 + visible_index as f32 * layout.line_height;
            text(
                ctx.dc,
                ctx.dw,
                &line_text,
                x0,
                y,
                text_w,
                layout.line_height,
                layout.text_size,
                500,
                palette.ink(0.94),
                Align::Left,
            );
        }
        if caret_line >= first_line && caret_line - first_line < max_lines {
            let y = y0 + (caret_line - first_line) as f32 * layout.line_height;
            let caret_h = layout.text_size * 1.15;
            fill_round(
                ctx.dc,
                caret_x.clamp(x0, x0 + text_w),
                y + (layout.line_height - caret_h) / 2.0,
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
            &ctx.settings.strings.notes_placeholder,
            x0,
            y0,
            text_w,
            layout.line_height,
            layout.text_size - 0.5,
            500,
            palette.ink(0.36),
            Align::Left,
        );
        return;
    }
    let chars: Vec<char> = state.text.chars().collect();
    let lines = wrap_chars(ctx.dw, &chars, layout.text_size, 500, text_w);
    for (index, line) in lines.iter().take(max_lines).enumerate() {
        let line_text: String = line.chars.iter().collect();
        let y = y0 + index as f32 * layout.line_height;
        text(
            ctx.dc,
            ctx.dw,
            &line_text,
            x0,
            y,
            text_w,
            layout.line_height,
            layout.text_size,
            500,
            palette.ink(0.94),
            Align::Left,
        );
    }
}
