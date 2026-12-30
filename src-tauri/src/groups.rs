//! Folders and sections that keep the library tidy. A game sits in at most one of them, and a
//! folder can itself sit in a section.

use crate::{Library, Result, since_epoch};
use serde::{Deserialize, Serialize};

const NO_GROUP: &str = "That folder or section no longer exists.";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GroupKind {
    Folder,
    Section,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub kind: GroupKind,
    /// The section a folder is in.
    pub section: Option<String>,
}

impl Library {
    fn group(&self, id: &str) -> Option<&Group> {
        self.groups.iter().find(|g| g.id == id)
    }

    /// Creates or changes a group so that it holds exactly `members` (games, or folders too for
    /// a section). Returns its id.
    pub fn save_group(&mut self, id: Option<String>, name: &str, kind: GroupKind, members: &[String]) -> Result<String> {
        let name = name.trim();
        if name.is_empty() {
            return Err("Give it a name.".into());
        }
        let id = match id {
            Some(id) => {
                self.groups.iter_mut().find(|g| g.id == id).ok_or(NO_GROUP)?.name = name.into();
                id
            }
            None => {
                let id = format!("g{:x}", since_epoch().as_micros());
                // A folder appears where its first game was.
                let first = members.first().and_then(|m| self.games.iter().find(|g| g.id == *m));
                let section = match kind {
                    GroupKind::Folder => first.and_then(|g| g.section.clone()),
                    GroupKind::Section => None,
                };
                self.groups.push(Group { id: id.clone(), name: name.into(), kind, section });
                id
            }
        };
        let own = Some(&id);
        let games = self.games.iter().filter(|g| g.folder.as_ref() == own || g.section.as_ref() == own).map(|g| &g.id);
        let folders = self.groups.iter().filter(|g| g.section.as_ref() == own).map(|g| &g.id);
        let gone: Vec<String> = games.chain(folders).filter(|member| !members.contains(member)).cloned().collect();
        self.place(&gone, None)?;
        self.place(members, Some(&id))?;
        Ok(id)
    }

    /// Moves games and folders into a group. Without one they leave the group they are in.
    pub fn place(&mut self, ids: &[String], target: Option<&str>) -> Result<()> {
        let target = target.map(|id| self.group(id).cloned().ok_or(NO_GROUP)).transpose()?;
        let section = target.as_ref().filter(|t| t.kind == GroupKind::Section).map(|t| t.id.clone());
        let folder = target.as_ref().filter(|t| t.kind == GroupKind::Folder).map(|t| t.id.clone());
        let sections: Vec<_> = self.groups.iter().map(|g| (g.id.clone(), g.section.clone())).collect();
        for game in self.games.iter_mut().filter(|g| ids.contains(&g.id)) {
            // Out of a folder, a game stays in the section the folder is in.
            let around = game.folder.take().and_then(|f| sections.iter().find(|(id, _)| *id == f)?.1.clone());
            game.section = if target.is_some() { section.clone() } else { around };
            game.folder = folder.clone();
        }
        if folder.is_none() {
            for group in self.groups.iter_mut().filter(|g| g.kind == GroupKind::Folder && ids.contains(&g.id)) {
                group.section = section.clone();
            }
        }
        Ok(())
    }

    /// Takes a group away. What was in it stays in the library.
    pub fn remove_group(&mut self, id: &str) {
        let around = self.group(id).and_then(|g| g.section.clone());
        self.groups.retain(|g| g.id != id);
        for game in &mut self.games {
            if game.folder.as_deref() == Some(id) {
                game.folder = None;
                game.section = around.clone();
            }
            game.section.take_if(|s| s == id);
        }
        for group in &mut self.groups {
            group.section.take_if(|s| s == id);
        }
    }

    /// Swaps a section with the one above (`up`) or below it.
    pub fn move_section(&mut self, id: &str, up: bool) {
        let sections: Vec<usize> =
            (0..self.groups.len()).filter(|&i| self.groups[i].kind == GroupKind::Section).collect();
        let Some(at) = sections.iter().position(|&i| self.groups[i].id == id) else { return };
        let other = if up { at.checked_sub(1) } else { Some(at + 1) };
        if let Some(&other) = other.and_then(|i| sections.get(i)) {
            self.groups.swap(sections[at], other);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library() -> Library {
        let game = |id: &str| format!(r#"{{"id":"{id}","name":"{id}","kind":"exe","path":"C:\\{id}.exe","added":1}}"#);
        let games = ["a", "b", "c"].map(game).join(",");
        serde_json::from_str(&format!(r#"{{"games":[{games}]}}"#)).unwrap()
    }

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    fn places(l: &Library) -> Vec<(Option<&str>, Option<&str>)> {
        l.games.iter().map(|g| (g.folder.as_deref(), g.section.as_deref())).collect()
    }

    #[test]
    fn games_move_between_folders_and_sections() {
        let mut l = library();
        let s = l.save_group(None, " Horror ", GroupKind::Section, &ids(&["a", "b"])).unwrap();
        let (s, name) = (s.as_str(), l.groups[0].name.clone());
        assert_eq!(name, "Horror");
        assert_eq!(places(&l), [(None, Some(s)), (None, Some(s)), (None, None)]);

        // A folder made from a game in the section lands in that section
        std::thread::sleep(std::time::Duration::from_millis(2));
        let f = l.save_group(None, "Old", GroupKind::Folder, &ids(&["a", "c"])).unwrap();
        let f = f.as_str();
        assert_eq!(l.group(f).unwrap().section.as_deref(), Some(s));
        assert_eq!(places(&l), [(Some(f), None), (None, Some(s)), (Some(f), None)]);

        // Unticking c takes it out, but it stays in the section
        l.save_group(Some(f.into()), "Old", GroupKind::Folder, &ids(&["a"])).unwrap();
        assert_eq!(places(&l), [(Some(f), None), (None, Some(s)), (None, Some(s))]);

        // Leaving the section, for games and folders alike
        l.place(&ids(&["b", f]), None).unwrap();
        assert_eq!(places(&l), [(Some(f), None), (None, None), (None, Some(s))]);
        assert_eq!(l.group(f).unwrap().section, None);

        l.place(&ids(&[f]), Some(s)).unwrap();
        l.remove_group(f);
        assert_eq!(places(&l), [(None, Some(s)), (None, None), (None, Some(s))]);
        l.remove_group(s);
        assert_eq!(places(&l), [(None, None); 3]);
        assert!(l.groups.is_empty() && l.games.len() == 3);
        assert!(l.place(&ids(&["a"]), Some("gone")).is_err());
        assert!(l.save_group(None, "  ", GroupKind::Folder, &[]).is_err());
    }

    #[test]
    fn sections_can_be_reordered() {
        let mut l = library();
        for (id, kind) in [("1", GroupKind::Section), ("f", GroupKind::Folder), ("2", GroupKind::Section)] {
            l.groups.push(Group { id: id.into(), name: id.into(), kind, section: None });
        }
        let order = |l: &Library| l.groups.iter().map(|g| g.id.clone()).collect::<String>();
        l.move_section("2", true);
        assert_eq!(order(&l), "2f1");
        l.move_section("2", true);
        l.move_section("1", false);
        assert_eq!(order(&l), "2f1");
        l.move_section("2", false);
        assert_eq!(order(&l), "1f2");
    }
}
