use super::zoom::{GRID_CAP, grid_indices};
use crate::sections::{self, GridFilter};
use crate::thumb_source::{self, ThumbKey};
use craft::behavior::{Flow, ItemLayout as _, Proposal, ScrollPos, Selection};
use craft::i18n::{Direction, Word};
use craft::theme::Mode;
use craft::ui::choice::Segmented;
use craft::ui::contract::Entry;
use craft::ui::contract::{ActivateOn, Bind, CollectionEvent, Gap, Pad, SelectMode, Show as _, ShowCollection as _, ShowContainer as _, ThemeScope};
use craft::ui::display::{Elide, Picture, Shade, Text};
use craft::ui::layout::RowAlign;
use craft::ui::layout_components::{Row, Stack};
use craft::ui::list::ThumbAspect;
use craft::ui::runtime::env::Env;
use craft::ui::style::{SurfaceKind, TypeRole};
use craft::ui::tile_grid::{ColumnRule, Tile, TileGrid};
use egui::{Rect, Ui};

/// The slide pictures for a show grid.
pub enum GridSource<'a> {
    /// Presentation slides rendered as thumbnails.
    Deck {
        /// Presentation.
        doc: &'a deckcraft_model::Presentation,
        /// Thumbnail store.
        thumbs: &'a craft::ui::primitives::Thumbnails<crate::thumb_source::ThumbKey>,
        /// Presentation thumbnail source.
        source: &'a crate::thumb_source::DeckThumbs,
        /// The section shown, when the deck has section tabs (#1544).
        filter: GridFilter,
    },
    /// Pictures received from the audience window.
    Pictures(&'a [craft::ui::primitives::CachedTexture]),
}

fn grid<'a>(aspect: f32) -> TileGrid<'a, usize> {
    TileGrid::new(Word::plain(tl!("All slides")))
        .column_rule(ColumnRule::fit_to_view(8))
        .aspect(aspect)
        .select(SelectMode::Single)
        .activate(ActivateOn::Click)
        .arrows_select(false)
        .slow_click_rename(false)
}

/// What the heading shows: the cap note of the browser popup's capped grid, or a deck's section tabs.
#[derive(Clone, Copy)]
enum Head<'a> {
    Plain { note: bool },
    Sections { doc: &'a deckcraft_model::Presentation, filter: GridFilter },
}

/// The heading, and the section tab picked in this pass.
fn heading(ui: &mut Ui, head: Head<'_>) -> Option<GridFilter> {
    let centred = || Row::new().fill_width().align(RowAlign::Center);
    centred().show(ui, |ui, _| {
        Text::new(Word::plain(tl!("All slides"))).role(TypeRole::Heading).elide(Elide::End).show(ui);
    });
    match head {
        Head::Plain { note: true } => {
            let env = Env::of(ui);
            let text = env.words.get(Word::plain("First {n} slides")).replace("{n}", &GRID_CAP.to_string());
            centred().show(ui, |ui, _| {
                Text::new(text.clone()).shade(Shade::Muted).elide(Elide::End).show(ui);
            });
            None
        }
        Head::Plain { note: false } => None,
        Head::Sections { doc, filter } => {
            let tabs = sections::tabs(doc);
            if tabs.is_empty() {
                return None;
            }
            let entries: Vec<Entry<GridFilter>> =
                tabs.into_iter().map(|(filter, name, count)| Entry::new(filter, format!("{name} ({count})"))).collect();
            let mut picked = None;
            centred().show(ui, |ui, _| {
                picked = Segmented::new(Word::plain("Sections"), Bind::given(filter), &entries).show(ui).value().copied();
            });
            picked
        }
    }
}

fn header() -> Stack<'static> {
    Stack::new().fill_width().gap(Gap::Tight)
}

fn rooms(ctx: &egui::Context, env: &Env, room: Rect, head: Head<'_>) -> (Rect, Rect) {
    // The sheet's `Pad::Roomy`.
    let room = room.shrink(env.tokens.space.pad.roomy);
    let height = header()
        .measure_with_env(ctx, env, Proposal::Ideal, |ui, _| {
            heading(ui, head);
        })
        .y
        .min(room.height().max(0.0));
    let head = Rect::from_min_size(room.min, egui::vec2(room.width(), height));
    let body = Rect::from_min_max(head.left_bottom(), room.max);
    (head, body)
}

fn grid_cells(ctx: &egui::Context, env: &Env, room: Rect, indices: &[usize], aspect: f32) -> Vec<Rect> {
    if indices.is_empty() || room.width() <= 0.0 || room.height() <= 0.0 {
        return vec![];
    }
    let source = craft::behavior::keyed(indices, |key: &usize| *key);
    let layout = grid(aspect).layout_in(&source, room.size(), env, ctx);
    let flow = Flow::new(room, env.direction == Direction::Rtl);
    (0..indices.len())
        .map(|at| {
            let local = layout.rect(at, ScrollPos::default());
            let span = flow.span(local.left(), local.width());
            Rect::from_min_size(egui::pos2(span.left(), room.top() + local.top()), local.size())
        })
        .collect()
}

/// What a pass of the grid asked for.
#[derive(Default)]
pub(crate) struct SheetOut {
    /// The slide activated.
    pub(crate) picked: Option<usize>,
    /// The section tab picked (#1544).
    pub(crate) filter: Option<GridFilter>,
}

/// Shows the same slide grid in the audience page, presenter page and popup. A deck's grid lists every slide of the
/// section shown and scrolls (#1544); the popup's pictures stop at [`GRID_CAP`].
pub(crate) fn sheet(ui: &mut Ui, slides: GridSource<'_>, current: usize, aspect: f32) -> SheetOut {
    let (indices, head) = match &slides {
        GridSource::Deck { doc, filter, .. } => {
            let filter = sections::valid(doc, *filter);
            (sections::grid_slides(doc, filter), Head::Sections { doc, filter })
        }
        GridSource::Pictures(pictures) => (grid_indices(pictures.len()), Head::Plain { note: false }),
    };
    let room = ui.available_rect_before_wrap();
    let mut out = SheetOut::default();
    // The sheet stands on the show's dark surface in every theme, as the letterbox around the slide does.
    Stack::new()
        .fill()
        .theme(ThemeScope::new().mode(Mode::Dark))
        .surface(SurfaceKind::Canvas)
        .pad(Pad::Roomy)
        .gap(Gap::None)
        .header(|ui, _| {
            header().show(ui, |ui, _| out.filter = heading(ui, head));
        })
        .show_at(ui, room, |ui, _| {
            let env = Env::of(ui);
            let source = craft::behavior::keyed(&indices, |key: &usize| *key);
            let mut selection = Selection::single(current);
            let thumb_aspect = ThumbAspect::from_ratio(aspect);
            let output = grid(aspect).selection(Bind::bound(&mut selection)).show_items(ui, &source, &mut |&index, _| {
                let hidden = matches!(&slides, GridSource::Deck { doc, .. } if doc.slides.get(index).is_some_and(|slide| slide.hidden));
                let template = if hidden { "{n}  Hidden" } else { "{n}" };
                let label = env.words.get(Word::plain(template)).replace("{n}", &(index + 1).to_string());
                // The tile carries the slide's name; its picture is decoration.
                let picture = match &slides {
                    GridSource::Deck { doc, thumbs, source, .. } => thumb_source::picture("", ThumbKey::Slide(doc.slides[index].id), thumbs, source),
                    GridSource::Pictures(pictures) => {
                        let texture = pictures[index];
                        Picture::painter("", thumb_aspect, move |cx, rect| {
                            cx.painter.image(texture.id, rect, texture.uv(), egui::Color32::WHITE);
                        })
                    }
                };
                Tile::new(label).picture(thumb_aspect, picture)
            });

            out.picked = output.response.events.iter().find_map(|event| match event {
                CollectionEvent::Activate(index) => Some(*index),
                _ => None,
            });
        });
    out
}

/// Recomputes a deck grid's bounds, unscrolled, with the heading, section tabs and inherited style used by the sheet.
pub(crate) fn cells(ctx: &egui::Context, env: &Env, room: Rect, doc: &deckcraft_model::Presentation, slides: &[usize], aspect: f32) -> Vec<Rect> {
    let filter = sections::valid(doc, GridFilter::All);
    let (_, room) = rooms(ctx, env, room, Head::Sections { doc, filter });
    grid_cells(ctx, env, room, slides, aspect)
}
