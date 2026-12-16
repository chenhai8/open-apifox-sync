use crate::{ProjectSettings, config::key, project_settings};
use openidea_plugin::{Error, FileKind, Project, host};

const GLOBAL: &str = "global:apifox";

pub struct Scope {
    pub repository: String,
    pub global: bool,
}

// Strip transport credentials, query parameters and the optional Git suffix before hashing
fn remote_identity(url: &str) -> String {
    let raw = url.split(['?', '#']).next().unwrap_or_default().trim_end_matches('/');
    let raw = raw.strip_suffix(".git").unwrap_or(raw);
    let address = if let Some((_,rest)) = raw.split_once("://") {
        let (authority,path) = rest.split_once('/').unwrap_or((rest,""));
        let host = authority.rsplit('@').next().unwrap_or_default().to_lowercase();
        format!("{host}/{path}")
    } else if let Some((_,rest)) = raw.split_once('@') {
        rest.replacen(':',"/",1)
    } else {
        raw.replace('\\',"/")
    };
    format!("git:{address}")
}

impl Scope {
    pub fn read(project: &Project, root: &str) -> Result<Self,Error> {
        let remotes = project.vcs_remotes()?;
        let remote = remotes.iter().find(|(name,_)| name=="origin")
            .or_else(|| if remotes.len()==1 { remotes.first() } else { None });
        let mut repository = root.to_owned();
        if let Some((_,url)) = remote.filter(|(_,url)| !url.trim().is_empty()) {
            repository = remote_identity(url);
        } else if project.stat(".git").is_ok_and(|s| s.kind==FileKind::File) {
            // A linked worktree points to <main checkout>/.git/worktrees/<name>
            let link = project.read_file(".git")?.replace('\\',"/");
            if let Some((main,_)) = link.trim().strip_prefix("gitdir: ")
                .and_then(|s| s.rsplit_once("/.git/worktrees/")) {
                if main.starts_with('/') || main.as_bytes().get(1)==Some(&b':') {
                    repository = main.to_owned();
                }
            }
        }
        let global = host::storage::get(&format!("scope-{}",key(&repository)))?.as_deref()==Some("global");
        Ok(Self {repository,global})
    }

    pub fn settings(&self, root: &str, global: bool) -> Result<ProjectSettings,Error> {
        let mut settings = if global {
            project_settings(GLOBAL)?
        } else if self.repository!=root && host::storage::get(&key(&self.repository))?.is_some() {
            project_settings(&self.repository)?
        } else {
            // Only legacy directory mappings used the checkout folder name for the root module
            let mut previous = project_settings(root)?;
            let folder = root.rsplit('/').next().unwrap_or(root);
            for row in &mut previous.rows {
                if row.source==folder { row.source=".".into(); }
            }
            previous
        };
        if settings.strategy.is_empty() { settings.strategy="KEEP_EXISTING".into(); }
        Ok(settings)
    }

    pub fn save(&self, global: bool, settings: &ProjectSettings) -> Result<(),Error> {
        let target = if global { GLOBAL } else { &self.repository };
        let data = serde_json::to_string(settings).map_err(|_| "映射序列化失败")?;
        host::storage::set(&key(target),&data)?;
        if global != self.global {
            host::storage::set(&format!("scope-{}",key(&self.repository)),if global {"global"} else {"project"})?;
        }
        Ok(())
    }
}
