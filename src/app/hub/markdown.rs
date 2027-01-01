//! Экспорт только по команде пользователя. Строки со страниц остаются текстом,
//! даже если содержат HTML, картинки или другие конструкции Markdown.
use super::{App, Board, Error, Kind, Notebook, Study, ToUi, eligible};
use crate::{storage::projects::tasks::Lane, system::dialog};
use std::{
    collections::{BTreeMap, HashMap},
    fmt::Write,
    path::PathBuf,
};

fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '\\' | '[' | ']' | '*' | '_' | '`' | '~' | '|' | '#' | '$' | '!' => {
                out.push('\\');
                out.push(c);
            }
            c if c.is_control() => out.push(' '),
            _ => out.push(c),
        }
    }
    out
}

fn block(out: &mut String, text: &str, prefix: &str) {
    for line in text.lines() {
        let line = line.trim_start();
        out.push_str(prefix);
        if line.starts_with(['-', '+', '=']) {
            out.push('\\');
        }
        out.push_str(&plain(line));
        out.push_str("  \n");
    }
    out.push('\n');
}

fn source(out: &mut String, title: &str, url: &str) {
    if eligible(url)
        && let Ok(parsed) = url::Url::parse(url)
    {
        let href = parsed
            .as_str()
            .replace('<', "%3C")
            .replace('>', "%3E")
            .replace('\\', "%5C")
            .replace('&', "&amp;");
        if title.is_empty() {
            let _ = writeln!(out, "<{href}>\n");
        } else {
            let _ = writeln!(out, "[{}](<{href}>)\n", plain(title));
        }
    }
}

fn document(
    study: &Study,
    book: &Notebook,
    project: Option<(&Board, &str)>,
    en: bool,
) -> Result<String, Error> {
    let tr = |ru: &'static str, eng: &'static str| if en { eng } else { ru };
    let mut sources = BTreeMap::new();
    let mut out = String::new();
    let tags: HashMap<_, _> = study
        .tags
        .iter()
        .map(|t| ((t.kind, t.key.as_str()), &t.tags))
        .collect();
    let labels = |out: &mut String, kind: Kind, key: &str| {
        if let Some(list) = tags.get(&(kind, key))
            && !list.is_empty()
        {
            let _ = writeln!(
                out,
                "**{}** {}\n",
                tr("Теги", "Tags"),
                plain(&list.join(", "))
            );
        }
    };
    if let Some((b, id)) = project {
        let p = b
            .get(id)
            .filter(|_| !b.archived.contains(id))
            .ok_or(Error::Changed)?;
        let _ = writeln!(out, "# {}\n", plain(&p.name));
        for n in &p.notes {
            let _ = writeln!(out, "## {}\n", plain(&n.title));
            block(&mut out, &n.text, "");
        }
        if let Some(url) = b.homes.get(id) {
            sources.insert(url.as_str(), "");
        }
        for s in &p.links {
            sources.insert(&s.url, &s.title);
        }
        if let Some(saved) = &p.saved {
            for tab in &saved.tabs {
                let name = if tab.alias.is_empty() {
                    &tab.title
                } else {
                    &tab.alias
                };
                sources.entry(&tab.url).or_insert(name);
            }
        }
        if let Some(tasks) = b.tasks.get(id) {
            for (lane, name) in [
                (Lane::Todo, tr("Планы", "To do")),
                (Lane::Doing, tr("В работе", "In progress")),
                (Lane::Done, tr("Готово", "Done")),
            ] {
                if !tasks.iter().any(|e| e.lane == lane) {
                    continue;
                }
                let _ = writeln!(out, "## {name}\n");
                for task in tasks.iter().filter(|e| e.lane == lane) {
                    let _ = writeln!(out, "### {}\n", plain(&task.title));
                    block(&mut out, &task.body, "");
                    for check in &task.checks {
                        let _ = writeln!(
                            out,
                            "- [{}] {}",
                            if check.done { "x" } else { " " },
                            plain(&check.text)
                        );
                    }
                    out.push('\n');
                    if let Some(link) = &task.link {
                        source(&mut out, &link.title, &link.url);
                        sources.insert(&link.url, &link.title);
                    }
                }
            }
        }
    } else {
        let _ = writeln!(out, "# Silqo · {}\n", tr("Материалы", "Materials"));
        for n in book.entries.iter().filter(|n| !n.archived) {
            let _ = writeln!(out, "## {}\n", plain(&n.title));
            if let Some(text) = &n.body {
                block(&mut out, text, "");
            }
            labels(&mut out, Kind::Note, &n.id);
            if let Some(url) = &n.url {
                source(&mut out, "", url);
                sources.insert(url.as_str(), n.title.as_str());
            }
        }
    }
    let mut first = true;
    for q in &study.quotes {
        if project.is_some() && !sources.contains_key(q.url.as_str()) {
            continue;
        }
        if first {
            let _ = writeln!(out, "## {}\n", tr("Цитаты", "Quotes"));
            first = false;
        }
        block(&mut out, &q.text, "> ");
        if !q.comment.is_empty() {
            block(&mut out, &q.comment, "");
        }
        labels(&mut out, Kind::Quote, &q.id);
        source(&mut out, &q.title, &q.url);
        sources.insert(&q.url, &q.title);
    }
    if !sources.is_empty() {
        let _ = writeln!(out, "## {}\n", tr("Источники", "Sources"));
        for (url, title) in sources {
            source(&mut out, title, url);
            labels(&mut out, Kind::Article, url);
            labels(&mut out, Kind::Bookmark, url);
        }
    }
    Ok(out)
}

fn save(mut path: PathBuf, md: &str) -> Result<(), Error> {
    use std::{fs::OpenOptions, io::Write};
    if path.extension().is_none() {
        path.set_extension("md");
    }
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"))
    {
        return Err(Error::SaveCopy);
    }
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|_| Error::SaveCopy)?;
    f.write_all(md.as_bytes())
        .and_then(|_| f.sync_all())
        .map_err(|_| Error::Storage)
}

impl App {
    pub(super) fn export_markdown(
        &self,
        project: Option<&str>,
        revision: u64,
    ) -> Result<(), Error> {
        let lang = self.settings.ui_language;
        let en = lang == crate::ui::Language::En;
        let study = Study::load(&self.paths)?;
        let text = if let Some(id) = project {
            let b = self
                .board
                .as_ref()
                .filter(|b| b.revision == revision)
                .ok_or(Error::Changed)?;
            document(&study, &Notebook::default(), Some((b, id)), en)?
        } else {
            if study.revision != revision {
                return Err(Error::Changed);
            }
            let book = Notebook::load(&self.paths).map_err(|_| Error::Storage)?;
            document(&study, &book, None, en)?
        };
        let name = format!(
            "Silqo-{}-{}.md",
            if project.is_some() {
                "project"
            } else {
                "notes"
            },
            crate::storage::now_secs()
        );
        if let Some(path) = dialog::pick(
            &self.win().window,
            dialog::Pick::Markdown(lang),
            if en {
                "Save as a new Markdown file"
            } else {
                "Сохранить в новый файл Markdown"
            },
            crate::downloads::folder().as_deref(),
            Some(&name),
        ) {
            save(path, &text)?;
            self.send(&ToUi::MarkdownSaved {});
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::study::{Color, Labels, Quote};
    #[test]
    fn escaped_markdown_keeps_sources_tags_and_does_not_replace_files() -> anyhow::Result<()> {
        let study = Study {
            quotes: vec![Quote {
                id: "q".into(),
                url: "https://silqo.test/guide?a=1&b=2".into(),
                title: "[sample]".into(),
                text: "<script>\n![x](url)".into(),
                comment: "**A**".into(),
                updated: 10,
                color: Color::Gold,
            }],
            tags: vec![Labels {
                kind: Kind::Quote,
                key: "q".into(),
                tags: vec!["Планы".into()],
            }],
            ..Study::default()
        };
        let md = document(&study, &Notebook::default(), None, true)?;
        assert!(
            md.contains("> &lt;script&gt;  \n> \\!\\[x\\](url)") && md.contains("\\*\\*A\\*\\*")
        );
        assert!(
            md.contains("**Tags** Планы") && md.contains("https://silqo.test/guide?a=1&amp;b=2")
        );
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("notes");
        save(path.clone(), &md)?;
        assert_eq!(save(path.clone(), "new"), Err(Error::SaveCopy));
        assert_eq!(
            save(path.with_extension("html"), "new"),
            Err(Error::SaveCopy)
        );
        assert_eq!(std::fs::read_to_string(path.with_extension("md"))?, md);
        Ok(())
    }
}
