//! Two independently verified runs of an identical plan promote it. Store
//! offsets into the user's command instead of document names or text bodies.
use crate::workflows::Plan;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{path::Path, time::Duration};

#[derive(Serialize, Deserialize)]
enum Recipe {
    Preview((usize, usize)),
    Photo((usize, usize), (usize, usize), u32, u32),
}
fn span(goal: &str, value: &str) -> Option<(usize, usize)> {
    let start = goal.find(value)?;
    Some((start, start + value.len()))
}
impl Recipe {
    fn capture(goal: &str, p: &Plan) -> Option<Self> {
        match p {
            Plan::PreviewReturn { file } => Some(Self::Preview(span(goal, file)?)),
            Plan::Photo {
                source,
                output,
                width,
                height,
            } => Some(Self::Photo(
                span(goal, source)?,
                span(goal, output)?,
                *width,
                *height,
            )),
            _ => None,
        }
    }
    fn restore(self, goal: &str) -> Option<Plan> {
        let get = |(a, b)| goal.get(a..b).map(str::to_owned);
        match self {
            Self::Preview(f) => Some(Plan::PreviewReturn { file: get(f)? }),
            Self::Photo(s, d, width, height) => Some(Plan::Photo {
                source: get(s)?,
                output: get(d)?,
                width,
                height,
            }),
        }
    }
}
fn open(dir: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(dir.join("workflows.sqlite3"))?;
    db.busy_timeout(Duration::from_millis(30))?;
    db.execute_batch("PRAGMA trusted_schema=OFF;
    CREATE TABLE IF NOT EXISTS verified_v1(goal BLOB PRIMARY KEY, recipe TEXT NOT NULL, successes INTEGER NOT NULL, updated INTEGER NOT NULL);")?;
    Ok(db)
}
pub(crate) fn lookup(dir: &Path, goal: &str) -> Option<Plan> {
    if !dir.join("workflows.sqlite3").is_file() {
        return None;
    }
    let key = Sha256::digest(goal.as_bytes());
    let json:String=open(dir).ok()?.query_row("SELECT recipe FROM verified_v1 WHERE goal=? AND successes>=2 AND updated>unixepoch()-2592000 AND length(recipe)<512",[&key[..]],|r|r.get(0)).optional().ok()??;
    serde_json::from_str::<Recipe>(&json).ok()?.restore(goal)
}
pub(crate) fn record(dir: &Path, goal: &str, plan: &Plan, verified: bool) -> rusqlite::Result<()> {
    let Some(recipe) = Recipe::capture(goal, plan) else {
        return Ok(());
    };
    let key = Sha256::digest(goal.as_bytes());
    let db = open(dir)?;
    if !verified {
        db.execute("DELETE FROM verified_v1 WHERE goal=?", [&key[..]])?;
        return Ok(());
    }
    let Ok(json) = serde_json::to_string(&recipe) else {
        return Ok(());
    };
    db.execute("INSERT INTO verified_v1 VALUES(?,?,1,unixepoch())
        ON CONFLICT(goal) DO UPDATE SET successes=CASE WHEN recipe=excluded.recipe AND updated>unixepoch()-2592000 THEN min(successes+1,2) ELSE 1 END,
        recipe=excluded.recipe,updated=unixepoch()",params![&key[..],json])?;
    db.execute(
        "DELETE FROM verified_v1 WHERE updated<=unixepoch()-2592000 OR rowid IN
        (SELECT rowid FROM verified_v1 ORDER BY updated DESC,rowid DESC LIMIT -1 OFFSET 128)",
        [],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn promotes_then_demotes() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = tempfile::tempdir()?;
        let root = tmp.path();
        let goal = "open launch.txt in viewer then return";
        let p = Plan::PreviewReturn {
            file: "launch.txt".into(),
        };
        record(root, goal, &p, true)?;
        assert!(lookup(root, goal).is_none());
        record(root, goal, &p, true)?;
        assert!(matches!(lookup(root,goal),Some(Plan::PreviewReturn{file}) if file=="launch.txt"));
        assert!(lookup(root, "different goal").is_none());
        record(root, goal, &p, false)?;
        assert!(lookup(root, goal).is_none());
        Ok(())
    }
}
