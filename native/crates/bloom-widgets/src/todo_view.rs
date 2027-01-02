//! To-Do widget: a compact checklist with toggle, inline edit, add and delete interactions.
//! State lives in `WidgetInstance::state` as `{ "items": [{ "text": "...", "done": false }] }`.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use windows::Win32::Graphics::Direct2D::ID2D1DeviceContext;
use windows::Win32::Graphics::DirectWrite::IDWriteFactory;

use crate::geometry::Rect;
use crate::gfx::Gfx;
use crate::layout::WidgetSize;
use crate::paint::{fill_circle, fill_round, line, stroke_round, text, text_width, Align};
use crate::registry::WidgetPaintCtx;
use crate::text_edit::{TextEdit, TextTarget};
use crate::theme::Palette;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoItem {
    pub text: String,
    #[serde(default)]
    pub done: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoState {
    #[serde(default)]
    pub items: Vec<TodoItem>,
}

impl TodoState {
    pub fn from_value(value: &Value) -> Self {
        serde_json::from_value(value.clone()).unwrap_or_default()
    }

    pub fn to_value(&self) -> Value {
        if self.items.is_empty() {
            Value::Null
        } else {
            serde_json::to_value(self).unwrap_or(Value::Null)
        }
    }

    pub fn toggle(&mut self, index: usize) {
        if let Some(item) = self.items.get_mut(index) {
            item.done = !item.done;
        }
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.items.len() {
            self.items.remove(index);
        }
    }

    pub fn add(&mut self, text: &str) {
        let text = text.trim();
        if !text.is_empty() {
            self.items.push(TodoItem {
                text: text.to_string(),
                done: false,
            });
        }
    }

    pub fn set_text(&mut self, index: usize, text: &str) {
        let text = text.trim().to_string();
        if let Some(item) = self.items.get_mut(index) {
            if text.is_empty() {
                self.items.remove(index);
            } else {
                item.text = text;
            }
        }
    }

    pub fn done_count(&self) -> usize {
        self.items.iter().filter(|item| item.done).count()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TodoHit {
    Add,
    Toggle(usize),
    Delete(usize),
    Edit(usize),
}

/// How the list is split into visible row slots for a footprint.
pub struct TodoGeometry {
    pub columns: Vec<Rect>,
    pub row_height: f32,
    pub capacity: usize,
    pub add_circle: (f32, f32, f32),
    pub header_y: f32,
    pub title_size: f32,
    pub row_text_size: f32,
}

pub fn geometry(size: WidgetSize) -> TodoGeometry {
    match size {
        WidgetSize::Square => TodoGeometry {
            columns: vec![Rect::new(14.0, 44.0, 172.0, 4.0 * 32.0)],
            row_height: 32.0,
            capacity: 4,
            add_circle: (177.0, 25.0, 12.5),
            header_y: 12.0,
            title_size: 15.0,
            row_text_size: 11.8,
        },
        WidgetSize::Tile => TodoGeometry {
            columns: vec![
                Rect::new(18.0, 44.0, 181.0, 4.0 * 33.0),
                Rect::new(213.0, 44.0, 181.0, 4.0 * 33.0),
            ],
            row_height: 33.0,
            capacity: 8,
            add_circle: (389.0, 25.0, 12.5),
            header_y: 12.0,
            title_size: 15.5,
            row_text_size: 12.0,
        },
    }
}

/// Visible `(row rect, item index, column rect)` for the current state and add-row mode.
pub fn visible_rows(size: WidgetSize, state: &TodoState, adding: bool) -> Vec<(Rect, usize, Rect)> {
    let geo = geometry(size);
    let item_capacity = geo.capacity.saturating_sub(usize::from(adding));
    let per_col = (geo.capacity / geo.columns.len()).max(1);
    let mut rows = Vec::new();
    for (index, _) in state.items.iter().take(item_capacity).enumerate() {
        let col = index / per_col;
        let row = index % per_col;
        let area = geo.columns[col.min(geo.columns.len() - 1)];
        let rect = Rect::new(
            area.x,
            area.y + row as f32 * geo.row_height,
            area.w,
            geo.row_height,
        );
        rows.push((rect, index, area));
    }
    rows
}

/// Row rect where the new-task input appears (last slot of the grid).
pub fn add_input_rect(size: WidgetSize) -> Rect {
    let geo = geometry(size);
    let per_col = (geo.capacity / geo.columns.len()).max(1);
    let slot = geo.capacity - 1;
    let col = slot / per_col;
    let row = slot % per_col;
    let area = geo.columns[col.min(geo.columns.len() - 1)];
    Rect::new(
        area.x,
        area.y + row as f32 * geo.row_height,
        area.w,
        geo.row_height,
    )
}

fn checkbox_rect(row: Rect, row_height: f32) -> Rect {
    Rect::new(row.x + 4.0, row.y + (row_height - 16.0) / 2.0, 16.0, 16.0)
}

fn delete_rect(row: Rect, row_height: f32) -> Rect {
    Rect::new(row.right() - 28.0, row.y, 26.0, row_height)
}

fn text_rect(row: Rect, row_height: f32) -> Rect {
    Rect::new(row.x + 29.0, row.y, row.w - 29.0 - 30.0, row_height)
}

pub fn hit_todo(
    size: WidgetSize,
    x: f32,
    y: f32,
    state: &TodoState,
    adding: bool,
) -> Option<TodoHit> {
    let geo = geometry(size);
    let (cx, cy, radius) = geo.add_circle;
    if (x - cx) * (x - cx) + (y - cy) * (y - cy) <= radius * radius {
        return Some(TodoHit::Add);
    }
    for (row, index, _) in visible_rows(size, state, adding) {
        if !row.contains(x, y) {
            continue;
        }
        if checkbox_rect(row, geo.row_height).contains(x, y) {
            return Some(TodoHit::Toggle(index));
        }
        if delete_rect(row, geo.row_height).contains(x, y) {
            return Some(TodoHit::Delete(index));
        }
        if text_rect(row, geo.row_height).contains(x, y) {
            return Some(TodoHit::Edit(index));
        }
    }
    None
}

fn paint_checkbox(dc: &ID2D1DeviceContext, gfx: &Gfx, rect: Rect, done: bool, palette: Palette) {
    if done {
        fill_round(dc, rect.x, rect.y, rect.w, rect.h, 5.0, palette.ink(0.88));
        // Check mark drawn in the surface background colour.
        let ink = palette.bg.fade(palette.opacity.max(0.85));
        let cx = rect.x + rect.w / 2.0;
        let cy = rect.y + rect.h / 2.0;
        line(dc, gfx, cx - 4.6, cy + 0.2, cx - 1.4, cy + 3.4, 1.9, ink);
        line(dc, gfx, cx - 1.4, cy + 3.4, cx + 4.8, cy - 3.2, 1.9, ink);
    } else {
        stroke_round(
            dc,
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            5.0,
            1.4,
            palette.ink(0.36),
        );
    }
}

fn paint_delete(dc: &ID2D1DeviceContext, gfx: &Gfx, row: Rect, row_height: f32, palette: Palette) {
    let target = delete_rect(row, row_height);
    let cx = target.x + target.w / 2.0;
    let cy = target.y + target.h / 2.0;
    let color = palette.ink(0.34);
    line(dc, gfx, cx - 3.6, cy - 3.6, cx + 3.6, cy + 3.6, 1.5, color);
    line(dc, gfx, cx + 3.6, cy - 3.6, cx - 3.6, cy + 3.6, 1.5, color);
}

/// Draws an inline editing row (new task or editing an existing task).
#[allow(clippy::too_many_arguments)]
fn paint_input_row(
    dc: &ID2D1DeviceContext,
    dw: &IDWriteFactory,
    gfx: &Gfx,
    row: Rect,
    row_height: f32,
    row_text_size: f32,
    edit: &TextEdit,
    placeholder: &str,
    palette: Palette,
) {
    fill_round(
        dc,
        row.x - 2.0,
        row.y + 2.0,
        row.w + 4.0,
        row_height - 4.0,
        10.0,
        palette.ink(0.07),
    );
    let check = checkbox_rect(row, row_height);
    stroke_round(
        dc,
        check.x + 2.0,
        check.y + 2.0,
        check.w - 4.0,
        check.h - 4.0,
        4.0,
        1.2,
        palette.ink(0.22),
    );
    let text_box = text_rect(row, row_height);
    let buffer = edit.text();
    if buffer.is_empty() {
        text(
            dc,
            dw,
            placeholder,
            text_box.x,
            text_box.y,
            text_box.w,
            text_box.h,
            row_text_size,
            500,
            palette.muted(),
            Align::Left,
        );
    } else {
        text(
            dc,
            dw,
            &buffer,
            text_box.x,
            text_box.y,
            text_box.w,
            text_box.h,
            row_text_size,
            500,
            palette.ink(0.95),
            Align::Left,
        );
    }
    let before = edit.before_cursor();
    let measured = text_width(dw, &before, row_text_size, 500);
    let caret_x = (text_box.x + measured + 0.6).min(text_box.right() - 1.0);
    let caret_h = row_text_size * 1.25;
    fill_round(
        dc,
        caret_x,
        row.y + (row_height - caret_h) / 2.0,
        1.6,
        caret_h,
        0.8,
        palette.ink(0.92),
    );
    let _ = gfx;
}

pub fn paint(ctx: &WidgetPaintCtx) {
    let palette = Palette::from_settings(ctx.settings);
    let state = TodoState::from_value(ctx.state);
    let geo = geometry(ctx.size);
    let adding = ctx
        .edit
        .is_some_and(|edit| edit.target == TextTarget::TodoAdd);

    // Header: title, progress and the + add button.
    let title_x = geo.columns[0].x;
    text(
        ctx.dc,
        ctx.dw,
        ctx.settings
            .strings
            .widget_name(crate::layout::WidgetKind::Todo, "To-Do"),
        title_x,
        geo.header_y,
        110.0,
        26.0,
        geo.title_size,
        600,
        palette.ink(0.93),
        Align::Left,
    );
    let done = state.done_count();
    let total = state.items.len();
    let hidden = total.saturating_sub(geo.capacity.saturating_sub(usize::from(adding)));
    let mut meta = if total == 0 {
        String::new()
    } else {
        format!("{done}/{total}")
    };
    if hidden > 0 {
        meta.push_str(&format!("  +{hidden}"));
    }
    if !meta.is_empty() {
        let meta_x = title_x + 51.0;
        let meta_w = if geo.columns.len() == 1 {
            let (cx, _, r) = geo.add_circle;
            cx - r - meta_x - 8.0
        } else {
            190.0
        };
        text(
            ctx.dc,
            ctx.dw,
            &meta,
            meta_x,
            geo.header_y + 1.0,
            meta_w.max(20.0),
            24.0,
            9.8,
            500,
            palette.muted(),
            Align::Left,
        );
    }
    let (cx, cy, radius) = geo.add_circle;
    fill_circle(ctx.dc, cx, cy, radius, palette.ink(0.07));
    let plus = radius * 0.42;
    line(
        ctx.dc,
        ctx.gfx,
        cx - plus,
        cy,
        cx + plus,
        cy,
        1.9,
        palette.ink(0.82),
    );
    line(
        ctx.dc,
        ctx.gfx,
        cx,
        cy - plus,
        cx,
        cy + plus,
        1.9,
        palette.ink(0.82),
    );

    if state.items.is_empty() && !adding {
        let (empty_x, empty_w) = match ctx.size {
            WidgetSize::Square => (16.0, 168.0),
            WidgetSize::Tile => (18.0, 376.0),
        };
        text(
            ctx.dc,
            ctx.dw,
            &ctx.settings.strings.todo_empty_title,
            empty_x,
            80.0,
            empty_w,
            26.0,
            14.0,
            600,
            palette.ink(0.72),
            Align::Center,
        );
        let empty_hint = if ctx.size == WidgetSize::Square {
            &ctx.settings.strings.todo_empty_square_hint
        } else {
            &ctx.settings.strings.todo_empty_tile_hint
        };
        text(
            ctx.dc,
            ctx.dw,
            empty_hint,
            empty_x,
            106.0,
            empty_w,
            20.0,
            if ctx.size == WidgetSize::Square {
                9.6
            } else {
                10.2
            },
            500,
            palette.muted(),
            Align::Center,
        );
        return;
    }

    for (row, index, _) in visible_rows(ctx.size, &state, adding) {
        let item = &state.items[index];
        if let Some(edit) = ctx
            .edit
            .filter(|edit| edit.target == TextTarget::TodoItem(index))
        {
            paint_input_row(
                ctx.dc,
                ctx.dw,
                ctx.gfx,
                row,
                geo.row_height,
                geo.row_text_size,
                edit,
                "",
                palette,
            );
            paint_delete(ctx.dc, ctx.gfx, row, geo.row_height, palette);
            continue;
        }
        let check = checkbox_rect(row, geo.row_height);
        paint_checkbox(ctx.dc, ctx.gfx, check, item.done, palette);
        let text_box = text_rect(row, geo.row_height);
        let size = geo.row_text_size;
        let color = if item.done {
            palette.ink(0.42)
        } else {
            palette.ink(0.92)
        };
        text(
            ctx.dc,
            ctx.dw,
            &item.text,
            text_box.x,
            text_box.y,
            text_box.w,
            text_box.h,
            size,
            500,
            color,
            Align::Left,
        );
        if item.done {
            let width = text_width(ctx.dw, &item.text, size, 500).min(text_box.w);
            if width > 2.0 {
                let cy = row.y + row_height_center(geo.row_height);
                line(
                    ctx.dc,
                    ctx.gfx,
                    text_box.x,
                    cy,
                    text_box.x + width,
                    cy,
                    1.1,
                    palette.ink(0.42),
                );
            }
        }
        paint_delete(ctx.dc, ctx.gfx, row, geo.row_height, palette);
    }

    if adding {
        if let Some(edit) = ctx.edit.filter(|edit| edit.target == TextTarget::TodoAdd) {
            let row = add_input_rect(ctx.size);
            paint_input_row(
                ctx.dc,
                ctx.dw,
                ctx.gfx,
                row,
                geo.row_height,
                geo.row_text_size,
                edit,
                &ctx.settings.strings.todo_new_task_placeholder,
                palette,
            );
        }
    }
}

fn row_height_center(row_height: f32) -> f32 {
    row_height / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_operations_toggle_edit_and_remove_items() {
        let mut state = TodoState::default();
        state.add("Buy milk");
        state.add("  ");
        state.add("Walk dog");
        assert_eq!(state.items.len(), 2);
        state.toggle(0);
        assert!(state.items[0].done);
        assert_eq!(state.done_count(), 1);
        state.set_text(1, "Walk the dog");
        assert_eq!(state.items[1].text, "Walk the dog");
        state.set_text(1, "   ");
        assert_eq!(state.items.len(), 1);
        let value = state.to_value();
        let parsed = TodoState::from_value(&value);
        assert_eq!(parsed, state);
        state.remove(0);
        assert!(state.to_value().is_null());
    }

    #[test]
    fn hit_testing_covers_toggle_edit_delete_and_add() {
        let mut state = TodoState::default();
        state.add("One");
        state.add("Two");
        let size = WidgetSize::Square;
        let geo = geometry(size);
        let rows = visible_rows(size, &state, false);
        let (row, _, _) = rows[0];
        let check = checkbox_rect(row, geo.row_height);
        assert_eq!(
            hit_todo(size, check.x + 2.0, check.y + 2.0, &state, false),
            Some(TodoHit::Toggle(0))
        );
        let text_box = text_rect(row, geo.row_height);
        assert_eq!(
            hit_todo(size, text_box.x + 6.0, row.y + 4.0, &state, false),
            Some(TodoHit::Edit(0))
        );
        let delete = delete_rect(row, geo.row_height);
        assert_eq!(
            hit_todo(size, delete.x + 4.0, row.y + 4.0, &state, false),
            Some(TodoHit::Delete(0))
        );
        let (cx, cy, _) = geo.add_circle;
        assert_eq!(hit_todo(size, cx, cy, &state, false), Some(TodoHit::Add));
        // While adding, only three existing items remain visible in the four square slots.
        let input = add_input_rect(size);
        assert!(!rows.iter().any(|(r, index, _)| *index == 3 && *r == input));
    }
}
