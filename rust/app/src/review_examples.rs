use crate::screens::review::Review;
use dispatch::{
    Binding, Branch, Endpoint, Inventory, InventoryRow, Remote, RemoteList, RepositoryPath, SetupEdit, SetupPage,
};
use dispatch_agent::engine::Setup;

// Build real inventories and replay edits so screenshots exercise the production plan.
pub fn example(scene: &str) -> Review {
    let search = matches!(scene, "long" | "matches" | "changed" | "retained" | "none");
    let split = search || matches!(scene, "routes" | "summary-routes");
    let backup_first = matches!(
        scene,
        "first" | "second" | "summary-one" | "summary-empty" | "summary-none"
    );
    let single = matches!(scene, "paired" | "sole");
    let mut names = if backup_first {
        vec!["backup", "origin"]
    } else if single {
        vec!["origin"]
    } else {
        vec!["origin", "backup"]
    };
    if split || matches!(scene, "summary-empty" | "summary-four" | "summary-none") {
        names.push("upstream");
    }
    let addresses = names
        .iter()
        .map(|&name| {
            let addr = match name {
                "backup" => "gitlab.com/legacycode/notes",
                "upstream" if split => "github.com/team/notes",
                "upstream" => "github.com/dev/notes",
                _ => "github.com/legacycode/notes",
            };
            (Remote(name.into()), addr.into())
        })
        .collect();
    let endpoint = |remote: &str, name: &str| Endpoint {
        remote: Remote(remote.into()),
        branch: Branch(name.into()),
    };
    let mut rows = vec![];
    let mut add = |name: &str, remote: &str| {
        let target = match name {
            "hotfix" | "release" if remote == "origin" => "production",
            _ => name,
        };
        let push = endpoint(remote, target);
        let pull = if split && name == "develop" {
            endpoint("upstream", name)
        } else {
            push.clone()
        };
        let binding = if remote.is_empty() {
            Binding::Unassigned
        } else {
            Binding::BoundRoute { pull, push }
        };
        rows.push(InventoryRow {
            branch: Branch(name.into()),
            binding,
        });
    };
    add("main", names[0]);
    if search {
        for name in [
            "api",
            "build",
            "develop",
            "docs",
            "release",
            "staging",
            "feature/login",
            "feature/menu",
            "feature/search",
        ] {
            add(name, "origin");
        }
        for n in 0..70 {
            add(&format!("topic-{n}"), "origin");
        }
    } else if split {
        add("develop", "origin");
        add("release", "origin");
    } else if scene == "summary-four" {
        for n in ["develop", "feature/login", "hotfix"] {
            add(n, "origin");
        }
    } else if single || backup_first {
        add("develop", "origin");
    }
    if !single && !backup_first {
        add(
            if scene == "backup"
                || scene == "origin"
                || scene == "assign"
                || scene == "pending"
                || scene == "summary-two"
            {
                "release"
            } else {
                "stable"
            },
            "backup",
        );
    }
    if single || matches!(scene, "origin" | "backup" | "assign" | "pending" | "summary-two") {
        add("experiment", "");
        add("hotfix", "");
    }
    let remotes = RemoteList(names.into_iter().map(|r| Remote(r.into())).collect());
    let mut r = Review::new(Setup::from_inventory(
        RepositoryPath("~/code/notes".into()),
        Branch("main".into()),
        remotes,
        Inventory(rows),
        addresses,
    ));
    let toggle = |r: &mut Review, n: &str| {
        r.setup.edit(
            r.page(),
            SetupEdit::ToggleRow {
                branch: Branch(n.into()),
            },
        )
    };
    match scene {
        "second" | "backup" => r.index = 1,
        "summary-four" => {
            for n in ["develop", "feature/login", "hotfix"] {
                toggle(&mut r, n);
            }
        }
        "routes" | "summary-routes" => {
            toggle(&mut r, "develop");
            toggle(&mut r, "release");
        }
        "summary-none" => toggle(&mut r, "main"),
        "sole" | "assign" | "pending" | "summary-two" => {
            r.index = r.pages.iter().position(|p| *p == SetupPage::AssignPage).unwrap();
            toggle(&mut r, "experiment");
            if matches!(scene, "assign" | "summary-two") {
                r.setup.edit(
                    r.page(),
                    SetupEdit::PickDestination {
                        branch: Branch("experiment".into()),
                        remote: Remote("backup".into()),
                    },
                );
            }
        }
        "matches" | "retained" | "changed" | "none" => {
            toggle(&mut r, "feature/login");
            r.query.text = "feature".into();
            if scene != "matches" {
                r.freeze(&r.plan());
                toggle(&mut r, "main");
            }
            if scene == "changed" {
                r.query.text = "api".into();
            }
            if scene == "none" {
                toggle(&mut r, "feature/login");
                r.query.text = "archive".into();
            }
            r.query.focused = scene != "retained";
        }
        _ => {}
    }
    if scene.starts_with("summary-") {
        r.index = r.pages.len() - 1;
    }
    r
}
