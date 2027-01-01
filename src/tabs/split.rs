//! В одном окне можно открыть две, три или четыре страницы. Третья занимает
//! нижнюю часть правого столбца, в сетке 2×2 нижняя строка идёт слева направо.
//! Формулы для рамок в ui/app.js совпадают с `Split::places`.

use tao::event_loop::EventLoopProxy;
use wry::WebView;

use super::{TabId, zoom::Area};
use crate::events::UserEvent;

/// Промежуток между половинами (логические px): в нём разделитель.
pub const GAP: f64 = 8.0;
/// Рамка вокруг каждой половины: у активной — цвета акцента.
pub const FRAME: f64 = 2.0;
/// Уже половина не бывает, пока область страницы позволяет.
pub const MIN_WIDTH: f64 = 220.0;
/// Доля левой половины у новой пары.
pub const DEFAULT_RATIO: f64 = 0.5;
/// Крайние доли, которые запоминаются (дальше всё равно упрётся в [`MIN_WIDTH`]).
const MIN_RATIO: f64 = 0.1;
const MAX_RATIO: f64 = 0.9;

/// Связанные вкладки одного окна.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Split {
    pub left: TabId,
    pub right: TabId,
    pub more: [Option<TabId>; 2],
    /// Доля левой половины в области страницы (без промежутка).
    pub ratio: f64,
}

impl Split {
    pub fn ids(self) -> impl Iterator<Item = TabId> {
        [self.left, self.right]
            .into_iter()
            .chain(self.more.into_iter().flatten())
    }

    pub fn has(&self, id: TabId) -> bool {
        self.ids().any(|t| t == id)
    }

    pub fn other(&self, id: TabId) -> Option<TabId> {
        self.has(id).then_some({
            if id == self.left {
                self.right
            } else {
                self.left
            }
        })
    }

    pub fn places(self, area: Area, framed: bool) -> Vec<(TabId, Area)> {
        let [left, right] = panes(area, self.ratio, framed);
        let rows = |column: Area| {
            let gap = if framed { GAP + FRAME * 2.0 } else { 0.0 };
            let top = ((column.h - gap) * 0.5).round().max(1.0);
            [
                Area { h: top, ..column },
                Area {
                    y: column.y + top + gap,
                    h: (column.h - top - gap).max(1.0),
                    ..column
                },
            ]
        };
        match self.more {
            [Some(a), Some(b)] => {
                let [tl, bl] = rows(left);
                let [tr, br] = rows(right);
                vec![(self.left, tl), (self.right, tr), (a, bl), (b, br)]
            }
            [Some(a), None] => {
                let [tr, br] = rows(right);
                vec![(self.left, left), (self.right, tr), (a, br)]
            }
            _ => vec![(self.left, left), (self.right, right)],
        }
    }
}

/// Доля, которую можно запомнить: конечная и не у самого края.
pub fn clamp_ratio(ratio: f64) -> f64 {
    if ratio.is_finite() {
        ratio.clamp(MIN_RATIO, MAX_RATIO)
    } else {
        DEFAULT_RATIO
    }
}

/// Ширина левой половины (с рамкой) в области `width`, где между половинами `gap`.
/// Каждой половине — не меньше [`MIN_WIDTH`]; узкая область — пополам.
fn left_width(width: f64, gap: f64, ratio: f64) -> f64 {
    let room = (width - gap).max(0.0);
    if room < 2.0 * MIN_WIDTH {
        return (room / 2.0).round();
    }
    (room * clamp_ratio(ratio))
        .round()
        .clamp(MIN_WIDTH, room - MIN_WIDTH)
}

/// Места страниц левой и правой половины в области `area` (логические px).
/// `framed` — обычный вид: промежуток с разделителем и рамки; без них — во весь
/// экран (F11), страницы встык.
pub fn panes(area: Area, ratio: f64, framed: bool) -> [Area; 2] {
    let (gap, frame) = if framed { (GAP, FRAME) } else { (0.0, 0.0) };
    let left = left_width(area.w, gap, ratio);
    let right = (area.w - gap - left).max(0.0);
    let inset = |x: f64, w: f64| Area {
        x: x + frame,
        y: area.y + frame,
        w: (w - 2.0 * frame).max(1.0),
        h: (area.h - 2.0 * frame).max(1.0),
    };
    [inset(area.x, left), inset(area.x + left + gap, right)]
}

/// Щелчок (или клавиатура) в странице: она получила фокус. Если это вторая половина
/// разделённого вида, она становится активной вкладкой (`App::on_page_focused`).
#[cfg(windows)]
pub fn watch(webview: &WebView, id: TabId, events: EventLoopProxy<UserEvent>) {
    use webview2_com::FocusChangedEventHandler;
    use wry::WebViewExtWindows;

    let handler = FocusChangedEventHandler::create(Box::new(move |_, _| {
        let _ = events.send_event(UserEvent::PageFocused(id));
        Ok(())
    }));
    let mut token = 0;
    // SAFETY: контроллер принадлежит webview и живёт столько же, сколько он.
    let result = unsafe { webview.controller().add_GotFocus(&handler, &mut token) };
    if let Err(err) = result {
        eprintln!("фокус страницы не отслеживается: {err}");
    }
}

/// WebKitGTK: фокус самого виджета страницы.
#[cfg(target_os = "linux")]
pub fn watch(webview: &WebView, id: TabId, events: EventLoopProxy<UserEvent>) {
    use gtk::{glib, prelude::*};
    use wry::WebViewExtUnix;

    let widget = webview.webview().upcast::<gtk::Widget>();
    widget.connect_focus_in_event(move |_, _| {
        let _ = events.send_event(UserEvent::PageFocused(id));
        glib::Propagation::Proceed
    });
}

#[cfg(not(any(windows, target_os = "linux")))]
pub fn watch(_webview: &WebView, _id: TabId, _events: EventLoopProxy<UserEvent>) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: f64, y: f64, w: f64, h: f64) -> Area {
        Area { x, y, w, h }
    }

    #[test]
    fn three_and_four_panes_cover_odd_sized_windows() {
        let grid = Split {
            left: 1,
            right: 2,
            more: [Some(3), Some(4)],
            ratio: 0.6,
        };
        let rect = area(5., 30., 997., 581.);
        let places = grid.places(rect, true);
        assert_eq!(places.len(), 4);
        for (_, pane) in &places[2..] {
            assert_eq!(pane.y + pane.h + FRAME, 611.);
        }
        assert_eq!(places[0].1.h + 4. + GAP + places[0].1.y, places[2].1.y);
        let three = Split {
            more: [Some(3), None],
            ..grid
        }
        .places(rect, false);
        assert_eq!(three[0].1.h, 581.);
        assert_eq!(three[1].1.y + three[1].1.h, three[2].1.y);
        assert_eq!(three[2].1.x + three[2].1.w, 1002.);
    }

    #[test]
    fn halves_share_the_page_area() {
        let [l, r] = panes(area(10.0, 80.0, 1008.0, 600.0), 0.5, true);
        // (1008 − 8) / 2 = 500 на каждую половину, внутри — рамка 2 px.
        assert_eq!(l, area(12.0, 82.0, 496.0, 596.0));
        assert_eq!(r, area(520.0, 82.0, 496.0, 596.0));
        // Правый край правой половины — край области.
        assert_eq!(r.x + r.w + FRAME, 10.0 + 1008.0);
    }

    #[test]
    fn ratio_moves_the_divider_but_keeps_minimum() {
        let [l, r] = panes(area(0.0, 0.0, 1008.0, 600.0), 0.3, true);
        assert_eq!(l.w + 2.0 * FRAME, 300.0);
        assert_eq!(r.w + 2.0 * FRAME, 700.0);
        // Почти до края — упирается в наименьшую ширину.
        let [l, r] = panes(area(0.0, 0.0, 1008.0, 600.0), 0.02, true);
        assert_eq!(l.w + 2.0 * FRAME, MIN_WIDTH);
        assert_eq!(r.w + 2.0 * FRAME, 1000.0 - MIN_WIDTH);
        let [_, r] = panes(area(0.0, 0.0, 1008.0, 600.0), 0.99, true);
        assert_eq!(r.w + 2.0 * FRAME, MIN_WIDTH);
        // Узкая область — пополам, что бы ни было в доле.
        let [l, r] = panes(area(0.0, 0.0, 400.0, 300.0), 0.8, true);
        assert_eq!(l.w, r.w);
    }

    #[test]
    fn fullscreen_halves_have_no_gap() {
        let [l, r] = panes(area(0.0, 0.0, 1920.0, 1080.0), 0.5, false);
        assert_eq!(l, area(0.0, 0.0, 960.0, 1080.0));
        assert_eq!(r, area(960.0, 0.0, 960.0, 1080.0));
    }

    #[test]
    fn odd_ratios_are_tamed() {
        assert_eq!(clamp_ratio(f64::NAN), DEFAULT_RATIO);
        assert_eq!(clamp_ratio(f64::INFINITY), DEFAULT_RATIO);
        assert_eq!(clamp_ratio(-3.0), MIN_RATIO);
        assert_eq!(clamp_ratio(0.42), 0.42);
        // Пустая область — без паники и отрицательных размеров.
        let [l, r] = panes(area(0.0, 0.0, 0.0, 0.0), 0.5, true);
        assert!(l.w >= 1.0 && r.w >= 1.0 && l.h >= 1.0);
    }

    #[test]
    fn pair_knows_its_halves() {
        let s = Split {
            more: [None; 2],
            left: 3,
            right: 7,
            ratio: 0.5,
        };
        assert!(s.has(3) && s.has(7) && !s.has(5));
        assert_eq!(s.other(3), Some(7));
        assert_eq!(s.other(7), Some(3));
        assert_eq!(s.other(5), None);
    }
}
