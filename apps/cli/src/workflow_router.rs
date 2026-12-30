//! Whole commands only. Never lowercase or normalize user data.
use crate::workflows::Plan;
use regex::Regex;
use std::sync::LazyLock;

fn command(body: &str) -> Regex {
    // A bare name is a token. Spaces require paired quotes to avoid consuming verbs.
    let body = body
        .replace("@name", r#"("[\w. -]+"|[\w.-]+?)"#)
        .replace("@text", r#"(?:"([^"\r\n]+)"|“([^”\r\n]+)”)"#)
        .replace(
            "@size",
            r"(?P<w>[0-9]{1,4})\s*(?:by|x|×)\s*(?P<h>[0-9]{1,4})(?: pixels|px)?",
        );
    Regex::new(&format!(
        r"(?i)\A(?:(?:can|could|would) you )?(?:please,? )?{body}\.?\z"
    ))
    .expect("fixed workflow grammar")
}

static CUTOUT: LazyLock<Regex> = LazyLock::new(|| {
    command(
        r"remove (?:the )?(?P<style>solid |white |complex |photo )?background from @name and (?:save|export)(?: it)? as @name",
    )
});
static BROWSE: LazyLock<Regex> = LazyLock::new(|| {
    command(
        r#"(?:open|visit|go to|navigate to|browse to|launch) (https?://[^\s<>"]+?)(?: in (?:my |the )?(?:browser|chromium))?"#,
    )
});
static SAVE: LazyLock<Regex> = LazyLock::new(|| {
    command(
        r"(?:save|create|write|make) (?:(?:a )?(?:text document|document|note|text file|file) (?:called |named )?)?@name (?:that says|containing|with(?: the text)?|saying) @text",
    )
});
static WRITE: LazyLock<Regex> =
    LazyLock::new(|| command(r"(?:save|write|put) @text (?:to|in|as|into) @name"));
static RENAME: LazyLock<Regex> = LazyLock::new(|| {
    command(
        r"rename @name (?:to|as) @name,? (?:and |then |and then )?(?:put|move) it (?:in|into|to) (?:the )?@name(?: folder)?",
    )
});
static MOVE: LazyLock<Regex> = LazyLock::new(|| {
    command(
        r"move @name (?:to|into) (?:the )?@name(?: folder)? (?:and (?:then )?rename (?:it )?to|as) @name",
    )
});
static CROP: LazyLock<[Regex; 2]> = LazyLock::new(|| {
    [
        command(
            r"make (?:a )?@size cent(?:er|re)[ -]crop of (?P<src>@name) and save (?:the resized image|it) as (?P<out>@name)",
        ),
        command(
            r"(?:cent(?:er|re)[ -]crop|crop and resize|resize and crop) (?P<src>@name) to @size,? (?:and )?(?:export|save)(?: it)? as (?P<out>@name)",
        ),
    ]
});
static PREVIEW: LazyLock<Regex> = LazyLock::new(|| {
    command(
        r"(?:show me|show|open|preview|view) @name(?: in (?:a |the )?text viewer)?,? (?:and |then |and then )?(?:take me back|go back|return|switch back) to (?:my |the )?browser",
    )
});

fn name(s: &str) -> String {
    s.trim_matches('"').to_owned()
}

pub(crate) fn route(goal: &str) -> Option<Plan> {
    if goal.len() > 8192 || goal.contains(['\n', '\r']) {
        return None;
    }
    // Dispatch by verb so a cold CLI process only compiles relevant expressions.
    let mut words = goal.split_ascii_whitespace();
    let mut verb = words.next()?;
    if ["can", "would", "could"]
        .iter()
        .any(|v| verb.eq_ignore_ascii_case(v))
    {
        if !words.next()?.eq_ignore_ascii_case("you") {
            return None;
        }
        verb = words.next()?;
    }
    if verb.trim_end_matches(',').eq_ignore_ascii_case("please") {
        verb = words.next()?;
    }
    match verb.to_ascii_lowercase().as_str() {
        "remove" => {
            let c = CUTOUT.captures(goal)?;
            let source = name(&c[2]);
            let output = name(&c[3]);
            match c
                .name("style")
                .map(|s| s.as_str().trim().to_ascii_lowercase())
                .as_deref()
            {
                Some("solid" | "white") => Some(Plan::RemoveBackground { source, output }),
                _ => Some(Plan::Segment { source, output }),
            }
        }
        "open" | "visit" | "go" | "navigate" | "browse" | "launch" if goal.contains("://") => {
            let c = BROWSE.captures(goal)?;
            Some(Plan::Browse {
                url: c[1].to_owned(),
            })
        }
        "save" | "create" | "write" | "put" | "make" if goal.contains(".txt") => {
            let (file, text) = if let Some(c) = SAVE.captures(goal) {
                (name(&c[1]), c.get(2).or_else(|| c.get(3))?.as_str())
            } else {
                let c = WRITE.captures(goal)?;
                (name(&c[3]), c.get(1).or_else(|| c.get(2))?.as_str())
            };
            Some(Plan::SaveText {
                file,
                text: text.to_owned(),
            })
        }
        "rename" | "move" => {
            let (source, filename, folder) = if verb.eq_ignore_ascii_case("rename") {
                let c = RENAME.captures(goal)?;
                (name(&c[1]), name(&c[2]), name(&c[3]))
            } else {
                let c = MOVE.captures(goal)?;
                (name(&c[1]), name(&c[3]), name(&c[2]))
            };
            Some(Plan::Organize {
                source,
                filename,
                folder,
            })
        }
        "make" | "center" | "centre" | "center-crop" | "centre-crop" | "crop" | "resize" => {
            let c = CROP.iter().find_map(|re| re.captures(goal))?;
            Some(Plan::Photo {
                source: name(&c["src"]),
                output: name(&c["out"]),
                width: c["w"].parse().ok()?,
                height: c["h"].parse().ok()?,
            })
        }
        "show" | "open" | "view" | "preview" => PREVIEW
            .captures(goal)
            .map(|c| Plan::PreviewReturn { file: name(&c[1]) }),
        _ => None,
    }
}

/// Only literal user requests can select files outside the workflow directory.
/// Never parse provider output or cached plans here.
pub(crate) fn selected_photo(
    text: &str,
    home: &std::path::Path,
    workspace: &std::path::Path,
) -> Result<Option<Plan>, String> {
    static SELECT: LazyLock<Regex> = LazyLock::new(|| {
        command(
            r#"(?:remove|erase|clear|cut out) (?:the )?(?:photo |complex )?background (?:from|of|on) (?:(?:my|the|this) )?(?P<file>"[^"\n]+"|[^"\n]+?)(?: (?:in|from|on) (?:my )?(?P<folder>Downloads|Pictures|Desktop|Documents)(?: folder)?)?"#,
        )
    });
    let Some(c) = SELECT.captures(text.trim().trim_end_matches(['.', '?', '!'])) else {
        return Ok(None);
    };
    let file = name(&c["file"]);
    let key = file.to_lowercase();
    if !c["file"].starts_with('"')
        && (matches!(key.as_str(), "photo" | "picture" | "image") || key.contains(" and "))
    {
        return Ok(None);
    }
    let path = std::path::Path::new(&file);
    let valid = |p: &std::path::Path| {
        p.extension()
            .and_then(|s| s.to_str())
            .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "jpg" | "jpeg" | "png"))
            && p.symlink_metadata().is_ok_and(|m| m.is_file())
    };
    let selected = |path: std::path::PathBuf| Ok(Some(Plan::Selected { path }));
    let folders = ["Pictures", "Downloads", "Desktop", "Documents"];
    let hint = "Choose a JPG or PNG with Select photo, or specify its full path.";
    if file.contains('/') {
        let path = if let Some(rel) = file.strip_prefix("~/") {
            home.join(rel)
        } else if path.is_absolute() {
            path.to_owned()
        } else if folders.iter().any(|d| path.starts_with(d)) {
            home.join(path)
        } else {
            return Err(hint.into());
        };
        if !valid(&path) {
            return Err(format!("Cannot open {}. {hint}", path.display()));
        }
        return selected(path);
    }
    let mut dirs = vec![];
    if c.name("folder").is_none() {
        dirs.push(workspace.to_owned());
    }
    for folder in folders {
        if c.name("folder")
            .is_none_or(|s| s.as_str().eq_ignore_ascii_case(folder))
        {
            dirs.push(home.join(folder));
        }
    }
    let mut found = None;
    for dir in dirs {
        let Ok(entries) = dir.read_dir() else {
            continue;
        };
        for entry in entries.flatten() {
            let p = entry.path();
            if ![p.file_name(), p.file_stem()]
                .into_iter()
                .flatten()
                .any(|s| s.to_string_lossy().to_lowercase() == key)
                || !valid(&p)
            {
                continue;
            }
            if found.is_some() {
                return Err(format!("Multiple photos match “{file}”. {hint}"));
            }
            found = Some(p);
        }
    }
    if let Some(p) = found {
        return selected(p);
    }
    if c.name("folder").is_some() || path.extension().is_some() {
        return Err(format!("No matching photo for “{file}”. {hint}"));
    }
    Ok(None)
}

/// Resolve a spoken stem only when it uniquely identifies a local photo.
/// Return a canonical goal so literal validation still runs on every plan.
pub(crate) fn natural_cutout(text: &str, root: &std::path::Path) -> Result<Option<String>, String> {
    static INTENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:remove|erase|clear|cut out)\b.{0,60}\bbackground\b")
            .expect("fixed cutout intent")
    });
    static PHOTO: LazyLock<Regex> = LazyLock::new(|| {
        command(
            r#"(?:remove|erase|clear|cut out) (?:the )?(?:photo |complex )?background(?: (?:from|of|on) (?:(?:my|the|this) )?(?P<photo>"[\w. -]+"|[\w.-]+?)(?: photo| image| picture)?)?(?: and (?:save|export)(?: it)? as (?P<out>[\w.-]+))?"#,
        )
    });
    let text = text.trim().trim_end_matches(['.', '!', '?']);
    if text.starts_with('/') || text.len() > 8192 || !INTENT.is_match(text) {
        return Ok(None);
    }
    if matches!(
        route(text),
        Some(Plan::Segment { .. } | Plan::RemoveBackground { .. })
    ) && text.to_lowercase().ends_with(".png")
    {
        return Ok(Some(text.to_owned()));
    }
    let hint = "Try “Remove the background from my photo” or name a file like plane.jpg";
    let folder = root.display();
    std::fs::create_dir_all(root).map_err(|e| format!("Cannot create {folder} ({e})"))?;
    let read_error = |e: std::io::Error| format!("Cannot read {folder} ({e})");
    let c = PHOTO.captures(text).ok_or(hint)?;
    let key = c
        .name("photo")
        .map(|m| name(m.as_str()).to_lowercase())
        .unwrap_or_default();
    let generic = matches!(key.as_str(), "" | "photo" | "image" | "picture");
    let mut found = None;
    for entry in std::fs::read_dir(root).map_err(read_error)? {
        let entry = entry.map_err(read_error)?;
        let path = entry.path();
        let Some(file) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if !matches!(
            path.extension()
                .and_then(|s| s.to_str())
                .map(str::to_ascii_lowercase)
                .as_deref(),
            Some("jpg" | "jpeg" | "png")
        ) || !entry.file_type().map_err(read_error)?.is_file()
            || (generic && stem.ends_with("-cutout"))
            || (!generic && key != file.to_lowercase() && key != stem.to_lowercase())
        {
            continue;
        }
        if found.is_some() {
            return Err(format!(
                "Multiple matching images in {folder}. Specify the exact filename including its extension."
            ));
        }
        found = Some((file.to_owned(), stem.to_owned()));
    }
    let (file, stem) = found.ok_or_else(|| if generic {
        format!("No source image found. Put a JPG or PNG directly in {folder}. Existing -cutout files are skipped.")
    } else {
        format!("No JPG or PNG matching “{key}” in {folder}. Check the filename.")
    })?;
    if file.len() > 128
        || file.starts_with(['.', '-'])
        || !file
            .chars()
            .all(|c| c.is_alphanumeric() || " ._-".contains(c))
    {
        return Err(format!(
            "Rename “{file}” in {folder} to a simple name like photo.jpg"
        ));
    }
    let mut output = c
        .name("out")
        .map(|m| m.as_str().to_owned())
        .unwrap_or_else(|| format!("{stem}-cutout"));
    if !output.ends_with(".png") {
        output.push_str(".png");
    }
    let goal = format!("Remove the background from \"{file}\" and save as \"{output}\"");
    if !matches!(route(&goal), Some(Plan::Segment { .. })) {
        return Err(hint.into());
    }
    Ok(Some(goal))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resolves_named_photos_without_guessing_or_following_links() {
        let home = tempfile::tempdir().expect("photo fixture");
        let dir = home.path();
        let find = |text: &str| selected_photo(text, dir, &dir.join("workflows"));
        for folder in ["Pictures", "Downloads"] {
            std::fs::create_dir(dir.join(folder)).expect("photo fixture");
            std::fs::write(dir.join(folder).join("Beach Trip.JPG"), []).expect("photo fixture");
        }
        assert!(find("Remove the background from Beach Trip").is_err());
        let photo = dir.join("Pictures/Beach Trip.JPG");
        for text in [
            "Remove the background from beach trip in my pictures".to_owned(),
            format!("Remove the background from \"{}\"", photo.display()),
        ] {
            assert!(matches!(find(&text),Ok(Some(Plan::Selected{path})) if path==photo));
        }
        std::os::unix::fs::symlink(&photo, dir.join("Pictures/link.jpg")).expect("photo fixture");
        assert!(find("Remove the background from link.jpg").is_err());
        assert!(
            find("Do not remove the background from Beach Trip")
                .expect("photo fixture")
                .is_none()
        );
    }
    #[test]
    fn cutout_creates_and_identifies_the_actual_folder() {
        let tmp = tempfile::tempdir().expect("photo fixture");
        let dir = tmp.path().join("workflows");
        let resolve = || natural_cutout("Remove the background from my photo", &dir);
        assert!(
            resolve()
                .expect_err("ambiguous or missing photo")
                .contains(dir.to_str().expect("photo fixture"))
        );
        assert!(dir.is_dir());
        std::fs::write(dir.join("Photo.JPG"), []).expect("photo fixture");
        assert!(
            resolve()
                .expect("photo fixture")
                .expect("photo fixture")
                .contains("Photo.JPG")
        );
        std::fs::write(dir.join("second.png"), []).expect("photo fixture");
        assert!(
            resolve()
                .expect_err("ambiguous or missing photo")
                .contains("Multiple")
        );
    }
    #[test]
    fn preserve_literals_and_reject_compound_commands() {
        assert!(
            matches!(route("Please write \"Hi There\" to \"Friday note.txt\"."),Some(Plan::SaveText{file,text}) if file=="Friday note.txt" && text=="Hi There")
        );
        assert!(
            matches!(route("Move draft.txt into Planning and rename it to brief.txt."),Some(Plan::Organize{folder,filename,..}) if folder=="Planning" && filename=="brief.txt")
        );
        assert!(
            matches!(route("Center-crop sky.png to 480×320 and save as banner.png."),Some(Plan::Photo{width:480,height:320,output,..}) if output=="banner.png")
        );
        assert!(matches!(
            route("Remove the solid background from logo.png and save as cutout.png."),
            Some(Plan::RemoveBackground {source, output}) if source=="logo.png" && output=="cutout.png"
        ));
        assert!(
            matches!(route("Remove the background from coffee.jpg and save as cutout.png."), Some(Plan::Segment{source,output}) if source=="coffee.jpg" && output=="cutout.png")
        );
        for text in [
            "remove background from logo.png and save as cutout.png then quit",
            "do not open https://example.org",
            "write \"hello\" to a.txt then launch browser",
            "preview report.txt",
            "resize sky.png to 40x40",
        ] {
            assert!(route(text).is_none());
        }
    }
}
