//! Закладки: звёздочка в адресной строке (Ctrl+D), панель закладок под ней,
//! подсказки, импорт из других браузеров.
//!
//! Папок отдельно нет: у закладки только путь (`folder`, «Панель закладок / A / B»),
//! а порядок на панели и в папках — порядок списка: папка стоит там, где её первая
//! закладка. Перетаскивание ([`Bookmarks::move_item`]) переставляет список и меняет
//! путь у перенесённого — ничего нового в `bookmarks.json` не появляется.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use super::{Paths, ReadGuard, now_secs, write_json};
use crate::ipc::Suggestion;

const FILE: &str = "bookmarks.json";
/// Корень панели закладок, как его называет импорт из Chrome и Firefox. Закладки
/// без папки (звёздочка) — тоже на панели, прямо на ней.
const BAR: &str = "Панель закладок";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Bookmark {
    pub url: String,
    pub title: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub added: u64,
}

/// Что перетащили на панели закладок или перед чем поставили.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ItemRef {
    /// Закладка: её место в списке, который получил интерфейс, и адрес — для сверки.
    Bookmark { i: usize, url: String },
    /// Папка: путь от корня. Папки панели начинаются с «Панель закладок»,
    /// остальные корни («Другие закладки», «Меню закладок»…) — сами по себе.
    Folder { path: Vec<String> },
}

#[derive(Debug, Default, Clone)]
pub struct Bookmarks {
    source: ReadGuard,
    items: Vec<Bookmark>,
    // При обновлении панели ищем адрес каждой вкладки. Для больших списков
    // переиспользуем отсортированные номера без копирования строк URL.
    by_url: std::sync::OnceLock<Vec<usize>>,
}

impl Bookmarks {
    pub fn load(paths: &Paths) -> Self {
        let mut list = Self::default();
        list.items = list.source.load(&paths.root.join(FILE)).unwrap_or_default();
        list
    }

    pub fn save(&self, paths: &Paths) -> anyhow::Result<()> {
        self.source.check()?;
        write_json(&paths.root.join(FILE), &self.items)
    }

    /// Все закладки по порядку (новые — в конце, перетаскивание переставляет):
    /// из них интерфейс строит панель закладок.
    pub fn items(&self) -> &[Bookmark] {
        &self.items
    }

    /// Убирает закладку (с панели закладок). `false` — такой и не было.
    pub fn remove(&mut self, url: &str) -> bool {
        let before = self.items.len();
        self.by_url.take();
        self.items.retain(|b| b.url != url);
        self.items.len() != before
    }

    pub fn contains(&self, url: &str) -> bool {
        if self.items.len() < 64 {
            return self.items.iter().any(|b| b.url == url);
        }
        let sorted = self.by_url.get_or_init(|| {
            let mut ids: Vec<_> = (0..self.items.len()).collect();
            ids.sort_unstable_by(|&a, &b| self.items[a].url.cmp(&self.items[b].url));
            ids
        });
        sorted
            .binary_search_by(|&i| self.items[i].url.as_str().cmp(url))
            .is_ok()
    }

    fn add(&mut self, url: &str, title: &str) {
        self.by_url.take();
        self.items.push(Bookmark {
            url: url.to_string(),
            title: title.to_string(),
            folder: String::new(),
            added: now_secs(),
        });
    }

    /// Ctrl+D добавляет одну запись. При сбое достаточно откатить её, без
    /// клонирования всей библиотеки и её адресного индекса.
    pub fn add_and_save(&mut self, paths: &Paths, url: &str, title: &str) -> anyhow::Result<()> {
        if self.contains(url) {
            return Ok(());
        }
        self.add(url, title);
        if let Err(error) = self.save(paths) {
            self.items.pop();
            return Err(error);
        }
        Ok(())
    }

    #[cfg(test)]
    pub fn toggle(&mut self, url: &str, title: &str) -> bool {
        if self.remove(url) {
            return false;
        }
        self.add(url, title);
        true
    }

    // Обмен только добавляет новые адреса в конец. Перед откатом сверяется
    // содержимое и всего списка, и его неизменившегося начала.
    pub(super) fn prefix(&self, len: usize) -> Option<Self> {
        Some(Self {
            items: self.items.get(..len)?.to_vec(),
            source: self.source,
            ..Self::default()
        })
    }

    /// Добавляет закладки, которых ещё нет. Возвращает число новых.
    pub fn merge(&mut self, incoming: Vec<Bookmark>) -> usize {
        let before = self.items.len();
        let mut known: HashSet<_> = self.items.iter().map(|b| b.url.clone()).collect();
        self.items
            .extend(incoming.into_iter().filter(|b| known.insert(b.url.clone())));
        if self.items.len() != before {
            self.by_url.take();
        }
        self.items.len() - before
    }

    /// Перетаскивание на панели закладок: `what` встаёт в папку `to` перед `before`
    /// (нет — в конец папки). Переносится только то, что есть: адреса и названия
    /// не меняются, у перенесённого меняется только путь папки. Папку нельзя
    /// положить в неё саму, закладку — в корень (корень закладок — это панель).
    /// `None` — переносить нечего, некуда или всё и так на месте.
    fn moved(
        &self,
        what: &ItemRef,
        to: &[String],
        before: Option<&ItemRef>,
    ) -> Option<Vec<Bookmark>> {
        let mut tree = Tree::build(&self.items);
        let dest = tree.find(to)?;
        let kid = tree.resolve(what, &self.items)?;
        let from = match kid {
            Kid::Mark(i) if dest != ROOT => tree.marks[i],
            Kid::Dir(d) if d != tree.bar && !tree.within(dest, d) => {
                // Папка «Панель закладок» в корне слилась бы с самой панелью.
                if dest == ROOT && tree.dirs[d].name == BAR {
                    return None;
                }
                Some(tree.dirs[d].parent)
            }
            _ => None,
        };
        let from = from?;
        let anchor = match before.map(|r| tree.resolve(r, &self.items)) {
            None => None,
            Some(Some(b)) if b != kid => Some(b),
            // Перед собой — остаётся на месте; перед тем, чего нет, — не туда.
            Some(_) => return None,
        };
        tree.dirs[from].kids.retain(|k| *k != kid);
        let kids = &mut tree.dirs[dest].kids;
        let at = match anchor {
            None => kids.len(),
            Some(b) => kids.iter().position(|k| *k == b)?,
        };
        kids.insert(at, kid);
        if let Kid::Dir(d) = kid {
            tree.dirs[d].parent = dest;
        }

        // Список заново — в порядке дерева: у каждой папки закладки подряд, и следующий
        // перенос не сдвинет соседей. Путь переписывается только у перенесённого.
        let mut placed = vec![false; self.items.len()];
        let mut items = Vec::with_capacity(self.items.len());
        for (i, d) in tree.order() {
            placed[i] = true;
            let mut b = self.items[i].clone();
            let path = tree.path(d);
            if parts(&b.folder) != path {
                b.folder = path.join(" / ");
            }
            items.push(b);
        }
        // Не http(s) панель не показывает: они в конце, как были.
        items.extend(
            self.items
                .iter()
                .zip(&placed)
                .filter(|(_, placed)| !**placed)
                .map(|(b, _)| b.clone()),
        );
        (items != self.items).then_some(items)
    }

    pub fn move_and_save(
        &mut self,
        paths: &Paths,
        what: &ItemRef,
        to: &[String],
        before: Option<&ItemRef>,
    ) -> anyhow::Result<()> {
        if let Some(items) = self.moved(what, to, before) {
            self.source.check()?;
            write_json(&paths.root.join(FILE), &items)?;
            self.by_url.take();
            self.items = items;
        }
        Ok(())
    }

    #[cfg(test)]
    fn move_item(&mut self, what: &ItemRef, to: &[String], before: Option<&ItemRef>) -> bool {
        let Some(items) = self.moved(what, to, before) else {
            return false;
        };
        self.by_url.take();
        self.items = items;
        true
    }

    pub fn search(&self, query: &str, limit: usize) -> Vec<Suggestion> {
        let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
        if words.is_empty() {
            return Vec::new();
        }
        self.items
            .iter()
            .filter(|b| {
                let hay = format!("{} {} {}", b.url, b.title, b.folder).to_lowercase();
                words.iter().all(|w| hay.contains(w.as_str()))
            })
            .take(limit)
            .map(|b| Suggestion {
                title: b.title.clone(),
                url: b.url.clone(),
                kind: "bookmark",
            })
            .collect()
    }
}

/// Путь папки закладки по частям, как его читает панель (`ui/bookmarks.js`, build):
/// пустая папка — сама панель.
fn parts(folder: &str) -> Vec<&str> {
    let parts: Vec<&str> = folder
        .split(" / ")
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() { vec![BAR] } else { parts }
}

/// Панель показывает только http(s)-закладки (`ui/bookmarks.js`, build).
fn shown(url: &str) -> bool {
    let starts = |p: &str| {
        url.get(..p.len())
            .is_some_and(|h| h.eq_ignore_ascii_case(p))
    };
    starts("https://") || starts("http://")
}

const ROOT: usize = 0;

/// Дерево папок, как его рисует панель: папка стоит среди соседей там, где в списке
/// её первая закладка.
struct Tree {
    /// `dirs[ROOT]` — корень: в нём «Панель закладок» и другие корни.
    dirs: Vec<Dir>,
    /// Папка «Панель закладок» (есть всегда, даже пустая: на панель можно перетащить).
    bar: usize,
    /// В какой папке закладка; `None` — панель её не показывает.
    marks: Vec<Option<usize>>,
}

struct Dir {
    name: String,
    parent: usize,
    kids: Vec<Kid>,
    /// Вложенные папки по имени — чтобы собрать дерево из тысяч закладок быстро.
    sub: HashMap<String, usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kid {
    Dir(usize),
    Mark(usize),
}

impl Tree {
    fn build(items: &[Bookmark]) -> Self {
        let mut tree = Self {
            dirs: vec![Dir {
                name: String::new(),
                parent: ROOT,
                kids: Vec::new(),
                sub: HashMap::new(),
            }],
            bar: ROOT,
            marks: vec![None; items.len()],
        };
        tree.bar = tree.child(ROOT, BAR);
        for (i, b) in items.iter().enumerate() {
            if !shown(&b.url) {
                continue;
            }
            let at = parts(&b.folder)
                .into_iter()
                .fold(ROOT, |at, name| tree.child(at, name));
            tree.dirs[at].kids.push(Kid::Mark(i));
            tree.marks[i] = Some(at);
        }
        tree
    }

    fn child(&mut self, at: usize, name: &str) -> usize {
        if let Some(&d) = self.dirs[at].sub.get(name) {
            return d;
        }
        let d = self.dirs.len();
        self.dirs.push(Dir {
            name: name.to_string(),
            parent: at,
            kids: Vec::new(),
            sub: HashMap::new(),
        });
        self.dirs[at].sub.insert(name.to_string(), d);
        self.dirs[at].kids.push(Kid::Dir(d));
        d
    }

    /// Папка по пути от корня; `[]` — сам корень.
    fn find(&self, path: &[String]) -> Option<usize> {
        path.iter()
            .try_fold(ROOT, |at, name| self.dirs[at].sub.get(name).copied())
    }

    fn resolve(&self, r: &ItemRef, items: &[Bookmark]) -> Option<Kid> {
        match r {
            ItemRef::Bookmark { i, url } => {
                let known = items.get(*i)?.url == *url && self.marks[*i].is_some();
                known.then_some(Kid::Mark(*i))
            }
            ItemRef::Folder { path } => self.find(path).filter(|&d| d != ROOT).map(Kid::Dir),
        }
    }

    /// `d` — это `top` или папка внутри неё.
    fn within(&self, mut d: usize, top: usize) -> bool {
        loop {
            if d == top {
                return true;
            }
            if d == ROOT {
                return false;
            }
            d = self.dirs[d].parent;
        }
    }

    fn path(&self, mut d: usize) -> Vec<&str> {
        let mut path = Vec::new();
        while d != ROOT {
            path.push(self.dirs[d].name.as_str());
            d = self.dirs[d].parent;
        }
        path.reverse();
        path
    }

    /// Закладки по порядку дерева (сверху вниз, папка — целиком): (номер, папка).
    fn order(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        let mut stack = vec![(ROOT, 0)];
        while let Some((d, k)) = stack.pop() {
            let Some(&kid) = self.dirs[d].kids.get(k) else {
                continue;
            };
            stack.push((d, k + 1));
            match kid {
                Kid::Mark(i) => out.push((i, d)),
                Kid::Dir(sub) => stack.push((sub, 0)),
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_merge_search() {
        let mut b = Bookmarks::default();
        assert!(b.toggle("https://a.example/", "Alpha"));
        assert!(b.contains("https://a.example/"));
        let added = b.merge(vec![
            Bookmark {
                url: "https://a.example/".into(),
                title: "dup".into(),
                folder: String::new(),
                added: 0,
            },
            Bookmark {
                url: "https://b.example/".into(),
                title: "Beta docs".into(),
                folder: "Rust".into(),
                added: 0,
            },
        ]);
        assert_eq!(added, 1);
        assert_eq!(b.search("rust beta", 5).len(), 1);
        assert!(!b.toggle("https://a.example/", ""));
        assert_eq!(b.items().len(), 1);
        assert!(b.remove("https://b.example/"));
        assert!(!b.remove("https://b.example/"));
        assert!(b.items().is_empty());
    }

    fn mark(url: &str, folder: &str) -> Bookmark {
        Bookmark {
            url: format!("https://{url}.example/"),
            title: url.into(),
            folder: folder.into(),
            added: 0,
        }
    }

    fn list(items: Vec<Bookmark>) -> Bookmarks {
        Bookmarks {
            items,
            ..Bookmarks::default()
        }
    }

    #[test]
    fn failed_add_or_move_leaves_the_list_and_index_unchanged() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let paths = Paths::open(dir.path().join("profile"))?;
        let file = paths.root.join(FILE);
        let mut list = list((0..300).map(|i| mark(&format!("page-{i}"), "")).collect());
        let before = list.items.clone();
        let url = "https://new.example/";
        assert!(list.contains("https://page-298.example/"));
        let last = at(&list, "page-299");
        let first = at(&list, "page-0");
        let bar = path_of(&[PZ]);
        std::fs::create_dir(&file)?;
        assert!(list.add_and_save(&paths, url, "New").is_err());
        assert!(!list.contains(url));
        assert!(
            list.move_and_save(&paths, &last, &bar, Some(&first))
                .is_err()
        );
        assert_eq!(list.items(), before);
        assert!(list.contains("https://page-298.example/"));
        let mut blocked = Bookmarks::load(&paths);
        std::fs::rename(&file, paths.root.join("blocked"))?;
        list.move_and_save(&paths, &last, &bar, Some(&first))?;
        list.add_and_save(&paths, url, "New")?;
        assert!(blocked.add_and_save(&paths, url, "Replace").is_err());
        let actual = Bookmarks::load(&paths);
        assert_eq!(actual.items(), list.items());
        assert_eq!(actual.items()[0].title, "page-299");
        assert_eq!(actual.items().len(), 301);
        Ok(())
    }

    #[test]
    fn address_index_tracks_edits_moves_and_restore_points() {
        let mut b = list((0..300).map(|i| mark(&format!("page-{i}"), "")).collect());
        let addr = "https://page-298.example/";
        assert!(b.contains(addr));
        assert!(b.remove(addr));
        assert!(!b.contains(addr));
        assert_eq!(b.merge(vec![mark("page-298", "")]), 1);
        assert!(b.contains(addr));
        let before = b.prefix(299).unwrap_or_default();
        assert_eq!(before.items().len(), 299);
        assert!(!before.contains(addr));
        assert!(b.move_item(
            &ItemRef::Bookmark {
                i: 299,
                url: addr.into()
            },
            &path_of(&[PZ]),
            Some(&ItemRef::Bookmark {
                i: 0,
                url: "https://page-0.example/".into()
            })
        ));
        for m in b.items() {
            assert!(b.contains(&m.url))
        }
        assert!(!b.toggle(addr, ""));
        assert!(!b.contains(addr));
    }

    /// Порядок и папки: «a@Панель закладок / F».
    fn dump(b: &Bookmarks) -> Vec<String> {
        b.items()
            .iter()
            .map(|m| format!("{}@{}", m.title, m.folder))
            .collect()
    }

    fn at(b: &Bookmarks, title: &str) -> ItemRef {
        let i = b
            .items()
            .iter()
            .position(|m| m.title == title)
            .unwrap_or(usize::MAX);
        ItemRef::Bookmark {
            i,
            url: format!("https://{title}.example/"),
        }
    }

    fn dir(path: &[&str]) -> ItemRef {
        ItemRef::Folder {
            path: path_of(path),
        }
    }

    fn path_of(path: &[&str]) -> Vec<String> {
        path.iter().map(|p| (*p).to_string()).collect()
    }

    const PZ: &str = "Панель закладок";

    #[test]
    fn moves_on_the_bar_and_keeps_paths() {
        // Со звёздочки — без папки, из Chrome — «Панель закладок»: на панели они рядом.
        let mut b = list(vec![mark("a", ""), mark("b", PZ), mark("c", "")]);
        let bar = path_of(&[PZ]);
        assert!(b.move_item(&at(&b, "c"), &bar, Some(&at(&b, "a"))));
        assert_eq!(dump(&b), ["c@", "a@", format!("b@{PZ}").as_str()]);
        // В конец панели.
        assert!(b.move_item(&at(&b, "c"), &bar, None));
        assert_eq!(dump(&b), ["a@", format!("b@{PZ}").as_str(), "c@"]);
        // Перед собой и на то же место — ничего не меняется.
        assert!(!b.move_item(&at(&b, "c"), &bar, Some(&at(&b, "c"))));
        assert!(!b.move_item(&at(&b, "c"), &bar, None));
    }

    #[test]
    fn moves_into_and_out_of_folders() {
        let f = format!("{PZ} / F");
        let mut b = list(vec![
            mark("x", &f),
            mark("y", ""),
            mark("z", &f),
            mark("w", ""),
        ]);
        // Панель: F (x, z), y, w. Закладку — в папку, в конец.
        assert!(b.move_item(&at(&b, "w"), &path_of(&[PZ, "F"]), None));
        assert_eq!(
            dump(&b),
            [
                format!("x@{f}"),
                format!("z@{f}"),
                format!("w@{f}"),
                "y@".into()
            ]
        );
        // Из папки на панель: папка, первая на панели, остаётся первой.
        assert!(b.move_item(&at(&b, "x"), &path_of(&[PZ]), None));
        assert_eq!(
            dump(&b),
            [
                format!("z@{f}"),
                format!("w@{f}"),
                "y@".into(),
                format!("x@{PZ}")
            ]
        );
        // Внутри папки: w перед z.
        assert!(b.move_item(&at(&b, "w"), &path_of(&[PZ, "F"]), Some(&at(&b, "z"))));
        assert_eq!(dump(&b)[..2], [format!("w@{f}"), format!("z@{f}")]);
        // Последняя закладка уходит из папки — папки больше нет.
        assert!(b.move_item(&at(&b, "w"), &path_of(&[PZ]), Some(&dir(&[PZ, "F"]))));
        assert!(b.move_item(&at(&b, "z"), &path_of(&[PZ]), Some(&at(&b, "w"))));
        assert_eq!(
            dump(&b),
            [
                format!("z@{PZ}"),
                format!("w@{PZ}"),
                "y@".into(),
                format!("x@{PZ}")
            ]
        );
    }

    #[test]
    fn moves_folders_with_everything_inside() {
        let rust = format!("{PZ} / Rust");
        let web = format!("{PZ} / Rust / Web");
        let mut b = list(vec![
            mark("a", ""),
            mark("r", &rust),
            mark("n", &format!("{PZ} / News")),
            mark("wb", &web),
        ]);
        // Панель: a, Rust (r, Web (wb)), News (n). Rust — в начало.
        assert!(b.move_item(&dir(&[PZ, "Rust"]), &path_of(&[PZ]), Some(&at(&b, "a"))));
        assert_eq!(
            dump(&b),
            [
                format!("r@{rust}"),
                format!("wb@{web}"),
                "a@".into(),
                format!("n@{PZ} / News")
            ]
        );
        // Rust — в News: пути внутри переписываются.
        assert!(b.move_item(&dir(&[PZ, "Rust"]), &path_of(&[PZ, "News"]), None));
        assert_eq!(
            dump(&b),
            [
                "a@".to_string(),
                format!("n@{PZ} / News"),
                format!("r@{PZ} / News / Rust"),
                format!("wb@{PZ} / News / Rust / Web"),
            ]
        );
        // Папку нельзя положить в неё саму или во вложенную.
        let news = path_of(&[PZ, "News"]);
        assert!(!b.move_item(&dir(&[PZ, "News"]), &news, None));
        assert!(!b.move_item(
            &dir(&[PZ, "News"]),
            &path_of(&[PZ, "News", "Rust", "Web"]),
            None
        ));
        // Саму панель и корень — тоже.
        assert!(!b.move_item(&dir(&[PZ]), &news, None));
        assert!(!b.move_item(&dir(&[]), &news, None));
    }

    #[test]
    fn rejects_what_is_not_there() {
        let mut b = list(vec![mark("a", ""), mark("b", "Другие закладки")]);
        let bar = path_of(&[PZ]);
        let before = dump(&b);
        // Устаревший номер или чужой адрес.
        let stale = ItemRef::Bookmark {
            i: 0,
            url: "https://b.example/".into(),
        };
        assert!(!b.move_item(&stale, &bar, None));
        let far = ItemRef::Bookmark {
            i: 7,
            url: "https://a.example/".into(),
        };
        assert!(!b.move_item(&far, &bar, None));
        // Нет такой папки.
        assert!(!b.move_item(&at(&b, "b"), &path_of(&[PZ, "Нет"]), None));
        // Закладка в корень (это была бы панель под другим именем).
        assert!(!b.move_item(&at(&b, "a"), &[], None));
        // «Перед» — не из этой папки.
        assert!(!b.move_item(&at(&b, "b"), &bar, Some(&dir(&["Другие закладки"]))));
        assert_eq!(dump(&b), before);
    }

    #[test]
    fn moves_between_the_bar_and_other_roots() {
        let mut b = list(vec![
            mark("o", "Другие закладки"),
            mark("m", "Меню закладок / Новости"),
            mark("a", ""),
            mark("file", ""),
        ]);
        b.items[3].url = "file:///C:/a.txt".into();
        // Панели нет (только «Другие закладки»), а перетащить на неё можно.
        assert!(b.move_item(&at(&b, "o"), &path_of(&[PZ]), Some(&at(&b, "a"))));
        assert_eq!(b.items()[0].folder, PZ);
        // Папка с панели — в корень, рядом с «Меню закладок».
        assert!(b.move_item(&dir(&["Меню закладок", "Новости"]), &[], None));
        assert_eq!(b.items()[2].folder, "Новости");
        // Корень — с панели: папка «Панель закладок» в корне слилась бы с панелью.
        let mut c = list(vec![mark("p", &format!("{PZ} / {PZ}"))]);
        assert!(!c.move_item(&dir(&[PZ, PZ]), &[], None));
        // Не http(s) панель не показывает: их не двигают, они в конце.
        assert_eq!(
            b.items().last().map(|m| m.url.as_str()),
            Some("file:///C:/a.txt")
        );
        let file = ItemRef::Bookmark {
            i: 3,
            url: "file:///C:/a.txt".into(),
        };
        assert!(!b.move_item(&file, &path_of(&[PZ]), None));
    }
}
