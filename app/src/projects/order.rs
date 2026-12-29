//! The order of the projects in their list, by the column someone chose. Their
//! worktrees are not in it: those stay below their project as they are.
use super::*;
use found_core::name::{sort_key, SortKey};
use std::cmp::Ordering;

/// What a project has in the column.
#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Value {
    /// The title decides.
    Nothing,
    Number(i64),
    Size(Option<u64>),
    Text(SortKey),
    /// Files that are not committed, the lines in them, and commits to push
    /// and to pull.
    Changes([usize; 4]),
}
/// Of all checkouts of a project together, as each can have work in it.
fn changes(repo: &Repo) -> [usize; 4] {
    repo.checkouts()
        .fold([0; 4], |[files, lines, push, pull], tree| {
            [
                files + tree.changes.len(),
                lines + tree.added + tree.removed,
                push + tree.ahead,
                pull + tree.behind,
            ]
        })
}
fn value(index: &Index, e: &Entry, field: usize) -> Value {
    let repo = index.at(&e.path).map(|(repo, _)| repo);
    match field {
        settings::BRANCH => {
            let main = repo.and_then(|repo| repo.checkouts().next());
            Value::Text(sort_key(main.map_or("", |tree| &tree.branch)))
        }
        settings::CHANGES => Value::Changes(repo.map(changes).unwrap_or_default()),
        // The folder it is in, as the column shows it.
        settings::LOCATION => {
            let around = e.path.parent().unwrap_or(&e.path);
            Value::Text(sort_key(&around.to_string_lossy()))
        }
        1 => Value::Number(e.modified),
        2 => Value::Number(e.created),
        3 => Value::Size(e.size),
        // A search can return a worktree on its own. Expanded children stay
        // with their project and are inserted after sorting.
        4 => index.project_row(&e.path)
            .map(|row| Value::Text(sort_key(&row.part.kind())))
            .unwrap_or(Value::Nothing),
        5 => Value::Number(e.accessed),
        6 => Value::Number(e.opens.into()),
        _ => Value::Nothing,
    }
}
pub fn sort(index: &Index, rows: &mut Vec<Entry>, (field, up): (usize, bool)) {
    let title = |e: &Entry| {
        let title = index.project_title(&e.path, false);
        sort_key(title.as_deref().unwrap_or(&e.name))
    };
    let all = rows.drain(..);
    let mut all: Vec<_> = all
        .map(|e| (value(index, &e, field), title(&e), e))
        .collect();
    let turned = |order: Ordering| if up { order } else { order.reverse() };
    all.sort_by(|(a, a_title, a_row), (b, b_title, b_row)| {
        let by_title = a_title
            .cmp(b_title)
            .then_with(|| a_row.path.cmp(&b_row.path));
        if field == 0 {
            return turned(by_title);
        }
        let by_value = match (a, b) {
            // What nobody measured is neither large nor small.
            (Value::Size(None), Value::Size(Some(_))) => Ordering::Greater,
            (Value::Size(Some(_)), Value::Size(None)) => Ordering::Less,
            _ => turned(a.cmp(b)),
        };
        by_value.then(by_title)
    });
    rows.extend(all.into_iter().map(|(_, _, e)| e))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A project in a made-up place, with a tree for each of its checkouts.
    fn project(root: &str, branch: &str, states: &[[usize; 4]]) -> Arc<Repo> {
        let trees = states
            .iter()
            .enumerate()
            .map(|(n, [files, lines, ahead, behind])| {
                let root = match n {
                    0 => PathBuf::from(root),
                    n => PathBuf::from(format!("{root} worktree {n}")),
                };
                let mut tree = Tree::default();
                tree.root = root;
                tree.branch = if n == 0 { branch } else { "aaa" }.into();
                tree.changes = vec![
                    git::Change {
                        code: " M".into(),
                        file: "a".into(),
                        from: None,
                    };
                    *files
                ];
                tree.added = *lines;
                tree.ahead = *ahead;
                tree.behind = *behind;
                tree
            });
        Arc::new(Repo {
            id: Path::new(root).join(".git"),
            icon: None,
            trees: trees.collect(),
            branches: vec![],
            refs: 0,
            remote: None,
            language: "",
            inspected: Instant::now(),
        })
    }
    fn index(repos: Vec<Arc<Repo>>) -> Index {
        let mut index = Index {
            repos,
            ..Default::default()
        };
        index.reindex();
        index
    }
    fn row(path: &str, size: Option<u64>) -> Entry {
        Entry::made(path.into(), name(Path::new(path)), true, size)
    }
    fn sorted(index: &Index, rows: &[Entry], by: (usize, bool)) -> Vec<String> {
        let mut rows = rows.to_vec();
        sort(index, &mut rows, by);
        rows.iter().map(|e| e.name.clone()).collect()
    }
    fn library() -> (Index, Vec<Entry>) {
        let repos = vec![
            project("/z/apple", "main", &[[0, 0, 0, 0]]),
            project("/a/fig10", "Feature/b", &[[1, 5, 0, 0], [2, 0, 0, 0]]),
            project("/a/fig9", "feature/a", &[[2, 90, 0, 0]]),
            project("/m/lime", "main", &[[0, 0, 0, 4]]),
            project("/m/pear", "main", &[[0, 0, 1, 0]]),
        ];
        let rows = repos.iter().map(|r| row(r.root().to_str().unwrap(), None));
        let rows = rows.collect();
        (index(repos), rows)
    }
    #[::core::prelude::v1::test]
    fn names_are_those_on_show() {
        let (mut index, rows) = library();
        assert_eq!(
            sorted(&index, &rows, (0, true)),
            ["apple", "fig9", "fig10", "lime", "pear"]
        );
        assert_eq!(
            sorted(&index, &rows, (0, false)),
            ["pear", "lime", "fig10", "fig9", "apple"]
        );
        let label = Label {
            alias: "Banana".into(),
            ..Default::default()
        };
        let id = PathBuf::from("/m/pear/.git");
        Arc::make_mut(&mut index.prefs).labels.insert(id, label);
        assert_eq!(
            sorted(&index, &rows, (0, true)),
            ["apple", "pear", "fig9", "fig10", "lime"]
        );
    }
    #[::core::prelude::v1::test]
    fn changes_are_of_all_checkouts_and_files_come_first() {
        let (index, rows) = library();
        let by = |up| sorted(&index, &rows, (settings::CHANGES, up));
        assert_eq!(by(false), ["fig10", "fig9", "pear", "lime", "apple"]);
        assert_eq!(by(true), ["apple", "lime", "pear", "fig9", "fig10"]);
    }
    #[::core::prelude::v1::test]
    fn the_same_branch_or_place_leaves_it_to_the_name() {
        let (index, rows) = library();
        let by = |field, up| sorted(&index, &rows, (field, up));
        let branch = settings::BRANCH;
        assert_eq!(by(branch, true), ["fig9", "fig10", "apple", "lime", "pear"]);
        assert_eq!(
            by(branch, false),
            ["apple", "lime", "pear", "fig10", "fig9"]
        );
        let place = settings::LOCATION;
        assert_eq!(by(place, true), ["fig9", "fig10", "lime", "pear", "apple"]);
        assert_eq!(by(place, false), ["apple", "lime", "pear", "fig9", "fig10"]);
        // All of these rows are projects.
        assert_eq!(by(4, false), by(0, true));
    }
    #[::core::prelude::v1::test]
    fn kind_distinguishes_a_worktree_found_on_its_own() {
        let (index, mut rows) = library();
        let linked = &index.repos[1].trees[1].root;
        rows.push(row(linked.to_str().unwrap(), None));
        let worktree = name(linked);
        let projects_first = sort_key(&tr("Project")) < sort_key(&tr("Worktree"));
        assert_eq!(sorted(&index, &rows, (4, projects_first)).last(), Some(&worktree));
        assert_eq!(sorted(&index, &rows, (4, !projects_first)).first(), Some(&worktree));
    }
    #[::core::prelude::v1::test]
    fn an_unknown_size_is_last_both_ways() {
        let index = Index::default();
        let rows = [
            row("/nowhere/b", None),
            row("/nowhere/large", Some(9)),
            row("/nowhere/a", None),
            row("/nowhere/small", Some(0)),
        ];
        assert_eq!(
            sorted(&index, &rows, (3, true)),
            ["small", "large", "a", "b"]
        );
        assert_eq!(
            sorted(&index, &rows, (3, false)),
            ["large", "small", "a", "b"]
        );
    }
}
