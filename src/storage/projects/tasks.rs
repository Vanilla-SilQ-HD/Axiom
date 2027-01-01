//! Локальная доска привязана к ID проекта. Старый обмен проектами передаёт
//! только Project, поэтому задачи не попадут в него без отдельного выбора.
use super::{Board, Error, Link, Result, key, key_ok};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Lane {
    Todo,
    Doing,
    Done,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Check {
    pub text: String,
    pub done: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Task {
    pub id: String,
    pub title: String,
    pub body: String,
    pub lane: Lane,
    pub checks: Vec<Check>,
    pub due: Option<u64>,
    pub remind: Option<u64>,
    pub link: Option<Link>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Template {
    Work,
    Study,
    Personal,
}

fn line(s: &str, n: usize) -> bool {
    !s.is_empty() && s.trim() == s && s.chars().count() <= n && !s.chars().any(char::is_control)
}
impl Task {
    pub fn valid(&self) -> bool {
        key_ok(&self.id)
            && line(&self.title, 160)
            && self.body.len() <= 16384
            && !self
                .body
                .chars()
                .any(|c| c.is_control() && !c.is_whitespace())
            && self.checks.len() <= 32
            && self.checks.iter().all(|c| line(&c.text, 240))
            && self.due.is_none_or(|v| (1..=253402300799).contains(&v))
            && self
                .remind
                .is_none_or(|r| r > 0 && self.due.is_some_and(|d| r <= d))
            && self.link.as_ref().is_none_or(Link::valid)
    }
}

pub fn valid_board(tasks: &[Task]) -> bool {
    let mut ids = HashSet::new();
    tasks.len() <= 192
        && tasks
            .iter()
            .all(|task| task.valid() && ids.insert(&task.id))
}

#[derive(Serialize, Debug)]
pub struct Alarm<'a> {
    project: &'a str,
    id: &'a str,
    title: &'a str,
    at: u64,
    due: u64,
}

impl Board {
    /// Сроки для виджета. Заголовки и описания задач остаются на доске.
    pub fn deadlines(&self) -> Vec<u64> {
        let mut due: Vec<_> = self
            .tasks
            .iter()
            .filter(|(id, _)| !self.archived.contains(*id))
            .flat_map(|(_, list)| list.iter())
            .filter(|t| t.lane != Lane::Done)
            .filter_map(|t| t.due)
            .collect();
        due.sort_unstable();
        due
    }

    pub fn alarms(&self) -> Vec<Alarm<'_>> {
        let mut rows: Vec<_> = self
            .tasks
            .iter()
            .filter(|(id, _)| !self.archived.contains(*id))
            .flat_map(|(id, list)| {
                list.iter()
                    .filter(|t| t.lane != Lane::Done)
                    .filter_map(|t| {
                        Some(Alarm {
                            project: id,
                            id: &t.id,
                            title: &t.title,
                            at: t.remind?,
                            due: t.due?,
                        })
                    })
            })
            .collect();
        rows.sort_by_key(|t| t.at);
        rows
    }

    fn task_list(&mut self, project: &str) -> Result<&mut Vec<Task>> {
        if self.archived.contains(project) || self.get(project).is_none() {
            return Err(Error::Changed);
        }
        Ok(self.tasks.entry(project.to_owned()).or_default())
    }

    pub(super) fn put_task(&mut self, project: &str, mut task: Task) -> Result<()> {
        let list = self.task_list(project)?;
        let create = task.id.is_empty();
        if create {
            task.id = key()?;
        }
        if !task.valid() {
            return Err(Error::Empty);
        }
        if create {
            if list.len() >= 192 {
                return Err(Error::Limit);
            }
            list.push(task);
        } else {
            let at = list
                .iter()
                .position(|t| t.id == task.id)
                .ok_or(Error::Changed)?;
            list[at] = task;
        }
        Ok(())
    }

    pub(super) fn move_task(
        &mut self,
        project: &str,
        id: &str,
        lane: Lane,
        before: Option<String>,
    ) -> Result<()> {
        let list = self.task_list(project)?;
        let at = list.iter().position(|t| t.id == id).ok_or(Error::Changed)?;
        let insert = match before {
            Some(target) if target != id => list
                .iter()
                .position(|t| t.id == target && t.lane == lane)
                .ok_or(Error::Changed)?,
            Some(_) => return Err(Error::Changed),
            None => list.len(),
        };
        let mut task = list.remove(at);
        task.lane = lane;
        list.insert(insert - usize::from(at < insert), task);
        Ok(())
    }

    pub(super) fn fill_template(&mut self, id: &str, template: Template, en: bool) -> Result<()> {
        let items = match (template, en) {
            (Template::Work, true) => (
                (
                    "Agree on the brief",
                    ["Define the outcome", "Set the deadline"],
                ),
                "Prepare a first draft",
                "Collect feedback",
            ),
            (Template::Work, false) => (
                (
                    "Согласовать задачу",
                    ["Описать результат", "Назначить срок"],
                ),
                "Подготовить черновик",
                "Собрать обратную связь",
            ),
            (Template::Study, true) => (
                ("Choose a topic", ["Write a question", "Find three sources"]),
                "Take reading notes",
                "Review key points",
            ),
            (Template::Study, false) => (
                (
                    "Выбрать тему",
                    ["Сформулировать вопрос", "Найти три источника"],
                ),
                "Подготовить конспект",
                "Повторить главное",
            ),
            (Template::Personal, true) => (
                ("Plan the week", ["Choose a priority", "Reserve time"]),
                "Gather useful links",
                "Review the week",
            ),
            (Template::Personal, false) => (
                (
                    "Составить план недели",
                    ["Выбрать приоритет", "Выделить время"],
                ),
                "Собрать полезные ссылки",
                "Подвести итоги недели",
            ),
        };
        let ((first, checks), second, third) = items;
        for (i, title) in [first, second, third].into_iter().enumerate() {
            self.put_task(
                id,
                Task {
                    id: String::new(),
                    title: title.to_owned(),
                    body: String::new(),
                    lane: Lane::Todo,
                    checks: if i == 0 {
                        checks
                            .map(|text| Check {
                                text: text.to_owned(),
                                done: false,
                            })
                            .to_vec()
                    } else {
                        vec![]
                    },
                    due: None,
                    remind: None,
                    link: None,
                },
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::projects::Edit;
    #[test]
    fn templates_routing_and_archived_reminders() -> anyhow::Result<()> {
        for template in [Template::Study, Template::Work, Template::Personal] {
            for english in [true, false] {
                let mut b = Board::default();
                let id = b
                    .edit(
                        Edit::Template {
                            name: "Lab".into(),
                            icon: "".into(),
                            color: "purple".into(),
                            template,
                            english,
                        },
                        None,
                    )?
                    .unwrap_or_default();
                let tasks = &b.tasks[&id];
                assert_eq!((tasks.len(), tasks[0].checks.len()), (3, 2));
                assert!(b.valid());
                let (mut t, next) = (tasks[0].clone(), tasks[2].id.clone());
                t.due = Some(9000);
                t.remind = Some(9001);
                assert!(b.put_task(&id, t.clone()).is_err());
                t.remind = Some(8900);
                t.checks[0].done = true;
                b.put_task(&id, t.clone())?;
                assert!(
                    b.move_task(&id, &t.id, Lane::Doing, Some(next.clone()))
                        .is_err()
                );
                b.move_task(&id, &t.id, Lane::Todo, Some(next))?;
                assert_eq!(b.tasks[&id][1], t);
                assert_eq!(b.alarms()[0].at, 8900);
                assert_eq!(b.deadlines(), [9000]);
                let mut imported = Board::default();
                imported.import(b.for_archive())?;
                assert_eq!(imported.tasks, b.tasks);
                b.archived.insert(id.clone());
                assert!(b.alarms().is_empty());
                assert!(b.deadlines().is_empty());
                assert!(b.put_task(&id, t.clone()).is_err());
                b.archived.remove(&id);
                b.move_task(&id, &t.id, Lane::Done, None)?;
                assert!(b.alarms().is_empty());
                assert!(b.deadlines().is_empty());
                let mut double = b.tasks[&id].clone();
                double.push(t);
                assert!(!valid_board(&double));
                assert!(b.valid());
            }
        }
        Ok(())
    }
}
