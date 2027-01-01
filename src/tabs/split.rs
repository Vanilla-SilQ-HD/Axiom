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

/// Вторая ось делится отдельно в каждой колонке. При повороте сетки
/// колонки становятся строками, а деление по высоте — делением по ширине.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layout {
    pub stacked: bool,
    pub cross: [f64; 2],
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            stacked: false,
            cross: [DEFAULT_RATIO; 2],
        }
    }
}

impl Layout {
    pub fn clean(self) -> Self {
        Self {
            cross: self.cross.map(clamp_ratio),
            ..self
        }
    }
}

pub const MAX_PRESETS: usize = 16;

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Preset {
    pub name: String,
    pub count: u8,
    pub ratio: f64,
    pub layout: Layout,
}

pub fn valid_name(name: &str) -> bool {
    name.trim() == name
        && (1..=48).contains(&name.chars().count())
        && crate::storage::session::valid_alias(name)
}

pub fn presets<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Preset>, D::Error> {
    use serde::Deserialize;
    let input = serde_json::Value::deserialize(d)?;
    let mut list = Vec::<Preset>::new();
    if let Some(items) = input.as_array() {
        for item in items.iter().take(MAX_PRESETS) {
            if let Ok(mut preset) = serde_json::from_value::<Preset>(item.clone())
                && (2..=4).contains(&preset.count)
                && valid_name(&preset.name)
                && list.iter().all(|other| other.name != preset.name)
            {
                preset.ratio = clamp_ratio(preset.ratio);
                preset.layout = preset.layout.clean();
                list.push(preset);
            }
        }
    }
    Ok(list)
}

/// Связанные вкладки одного окна.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Split {
    pub left: TabId,
    pub right: TabId,
    pub more: [Option<TabId>; 2],
    /// Доля левой половины в области страницы (без промежутка).
    pub ratio: f64,
    pub layout: Layout,
    /// Только до выхода из режима фокуса. В сеанс и шаблоны не попадает.
    pub focus: bool,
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
        let stacked = self.layout.stacked;
        let [left, right] = divide(area, self.ratio, stacked, framed);
        let [a, b] = self.layout.cross;
        let slots = match self.more {
            [Some(x), Some(y)] => {
                let [tl, bl] = divide(left, a, !stacked, framed);
                let [tr, br] = divide(right, b, !stacked, framed);
                vec![(self.left, tl), (self.right, tr), (x, bl), (y, br)]
            }
            [Some(x), None] => {
                let [tr, br] = divide(right, b, !stacked, framed);
                vec![(self.left, left), (self.right, tr), (x, br)]
            }
            _ => vec![(self.left, left), (self.right, right)],
        };
        slots
            .into_iter()
            .map(|(id, rect)| (id, inset(rect, framed)))
            .collect()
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

/// Дробные координаты округляем только на общей границе. На узком экране
/// обе части получают половину доступного места. Геометрию повторяет ui/app.js.
fn divide(area: Area, ratio: f64, stacked: bool, framed: bool) -> [Area; 2] {
    let (size, min) = if stacked {
        (area.h, 112.0)
    } else {
        (area.w, MIN_WIDTH)
    };
    let gap = if framed { GAP } else { 0.0 };
    let room = (size - gap).max(0.0);
    let first = if room < 2. * min {
        (room / 2.).round()
    } else {
        (room * clamp_ratio(ratio)).round().clamp(min, room - min)
    };
    let second = (room - first).max(0.0);
    if stacked {
        [
            Area { h: first, ..area },
            Area {
                y: area.y + first + gap,
                h: second,
                ..area
            },
        ]
    } else {
        [
            Area { w: first, ..area },
            Area {
                x: area.x + first + gap,
                w: second,
                ..area
            },
        ]
    }
}

fn inset(rect: Area, framed: bool) -> Area {
    let frame = if framed { FRAME } else { 0.0 };
    Area {
        x: rect.x + frame,
        y: rect.y + frame,
        w: (rect.w - 2. * frame).max(1.0),
        h: (rect.h - 2. * frame).max(1.0),
    }
}

#[cfg(test)]
fn panes(area: Area, ratio: f64, framed: bool) -> [Area; 2] {
    divide(area, ratio, false, framed).map(|p| inset(p, framed))
}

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
    fn independent_dividers_and_transpose() {
        let mut grid = Split {
            left: 1,
            right: 2,
            more: [Some(3), Some(4)],
            ratio: 0.6,
            layout: Layout {
                stacked: false,
                cross: [0.3, 0.75],
            },
            focus: false,
        };
        let rect = area(0., 0., 1008., 808.);
        let places = grid.places(rect, true);
        assert_eq!(places[0].1.h, 236.);
        assert_eq!(places[1].1.h, 596.);
        assert_eq!(places[2].1.x, 2.);
        assert_eq!(places[3].1.x, 610.);
        grid.layout.stacked = true;
        let places = grid.places(rect, true);
        assert_eq!(places[0].1.w, 296.);
        assert_eq!(places[1].1.w, 746.);
        assert_eq!(places[2].1.y, 2.);
        assert_eq!(places[3].1.y, 490.);
        assert_eq!(places[1].1.h, 316.);
    }

    #[test]
    fn three_and_four_panes_cover_odd_sized_windows() {
        let grid = Split {
            left: 1,
            right: 2,
            more: [Some(3), Some(4)],
            ratio: 0.6,
            layout: Layout::default(),
            focus: false,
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
            layout: Layout::default(),
            focus: false,
        };
        assert!(s.has(3) && s.has(7) && !s.has(5));
        assert_eq!(s.other(3), Some(7));
        assert_eq!(s.other(7), Some(3));
        assert_eq!(s.other(5), None);
    }
}
