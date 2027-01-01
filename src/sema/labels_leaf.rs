//! Leaves for languages (labels.sys): which one each reference to native
//! code is in.

use crate::vcc::types::*;
use std::collections::BTreeMap;

/// Reports each label that repeats an earlier one of the declaration called
/// name: it has one reference for each language.
pub fn repeated_labels(name: Str, labels: List<OptIdent>) -> Result<List<Diag>, String> {
    let mut seen: Vec<&Str> = vec![];
    let mut out = vec![];
    for l in labels.iter() {
        let OptIdent::Some(l) = l else { continue };
        if seen.contains(&&l.name) {
            out.push(Diag {
                msg: format!(
                    "{name} has two references labeled {}: write one for each language",
                    l.name
                )
                .into(),
                span: l.span.clone(),
            });
        }
        seen.push(&l.name);
    }
    Ok(out.into())
}

pub fn impl_labels(imps: List<ImplRef>) -> Result<List<OptIdent>, String> {
    Ok(imps.iter().map(|i| i.label.clone()).collect())
}

/// A declaration's reference to native code, whatever it declares.
pub struct Reference {
    pub label: OptIdent,
    pub file: Str,
    pub span: Span,
}

/// What resolve_refs finds: the language of each reference ("" for one that's
/// in none), and what's wrong or to be told.
pub struct Resolved {
    pub langs: Vec<Str>,
    pub error: Option<Diag>,
    pub notice: Option<Notice>,
}

/// The language a file's extension meant before labels.
fn by_extension(file: &str) -> Option<&'static str> {
    match file.rsplit_once('.')?.1 {
        "go" => Some("go"),
        "rs" => Some("rust"),
        _ => None,
    }
}

/// Says which language each of a declaration's references is in, by the
/// rules ResolveLabels gives. The declaration starts with keyword (`func`)
/// and its name, which is at `at`, in the file whose text is src; shown is
/// its name for messages.
pub fn resolve_refs(
    keyword: &str,
    shown: &str,
    at: &Span,
    refs: &[Reference],
    langs: &[Str],
    src: &str,
) -> Resolved {
    let mut out: Vec<Str> = refs
        .iter()
        .map(|r| match &r.label {
            OptIdent::Some(l) => l.name.clone(),
            OptIdent::None => "".into(),
        })
        .collect();
    let bare: Vec<usize> = (0..refs.len()).filter(|&i| out[i].is_empty()).collect();
    let Some(&first) = bare.first() else {
        return Resolved {
            langs: out,
            error: None,
            notice: None,
        };
    };
    if let [only] = langs {
        for &i in &bare {
            out[i] = only.clone();
        }
        let n = out.iter().filter(|l| *l == only).count();
        let error = (n > 1).then(|| Diag {
            msg: format!(
                "{shown} has {n} references for {only}: one without a label is for the project's only language, so label those for others, like go: \"file:name\""
            )
            .into(),
            span: refs[first].span.clone(),
        });
        return Resolved {
            langs: out,
            error,
            notice: None,
        };
    }
    // The first with an extension is its language's, unless a label has it.
    for &i in &bare {
        if let Some(l) = by_extension(&refs[i].file)
            && !out.iter().any(|o| **o == *l)
        {
            out[i] = l.into();
        }
    }
    if langs.is_empty() {
        return Resolved {
            langs: out,
            error: None,
            notice: None,
        };
    }
    let mut notes: Vec<Str> = vec![];
    if let Some(d) = corrected(keyword, at, refs, &out, src) {
        notes.push(d.into());
    }
    for &i in bare.iter().filter(|&&i| out[i].is_empty()) {
        let written = src.get(refs[i].span.at as usize..refs[i].span.end as usize);
        notes.push(
            format!(
                "not used by any language now: {}",
                written.unwrap_or_default()
            )
            .into(),
        );
    }
    let notice = Notice {
        level: "warning".into(),
        msg: format!(
            "{shown} doesn't say which language each reference is for: label them (its files' extensions say it only until the next release)"
        )
        .into(),
        span: at.clone(),
        notes: notes.into(),
    };
    Resolved {
        langs: out,
        error: None,
        notice: Some(notice),
    }
}

/// Says which language each reference of the native type called shown is in:
/// as resolve_refs, but an extension never says it.
fn resolve_native(shown: &str, refs: &[Reference], langs: &[Str]) -> Resolved {
    if langs.len() == 1 {
        let start = Span {
            at: 0,
            end: 0,
            file: 0,
        };
        return resolve_refs("type", shown, &start, refs, langs, "");
    }
    let bare = refs.iter().find(|r| matches!(r.label, OptIdent::None));
    let error = bare.filter(|_| !langs.is_empty()).map(|r| Diag {
        msg: format!(
            "{shown} doesn't say which language this type is in, and the project has {}: label it, like {}: {:?}",
            language_tables(langs),
            by_extension(&r.file).unwrap_or(&langs[0]),
            format!("{}:..", r.file),
        )
        .into(),
        span: r.span.clone(),
    });
    Resolved {
        langs: refs
            .iter()
            .map(|r| match &r.label {
                OptIdent::Some(l) => l.name.clone(),
                OptIdent::None => "".into(),
            })
            .collect(),
        error,
        notice: None,
    }
}

fn references(imps: &[ImplRef]) -> Vec<Reference> {
    imps.iter()
        .map(|i| Reference {
            label: i.label.clone(),
            file: i.file.clone(),
            span: i.span.clone(),
        })
        .collect()
}

fn written_labels(refs: &[Reference]) -> Vec<Ident> {
    refs.iter()
        .filter_map(|r| match &r.label {
            OptIdent::Some(l) => Some(l.clone()),
            OptIdent::None => None,
        })
        .collect()
}

/// The references, each in the language of the same index.
fn in_langs(imps: &[ImplRef], langs: Vec<Str>) -> List<ImplRef> {
    imps.iter()
        .zip(langs)
        .map(|(i, lang)| ImplRef { lang, ..i.clone() })
        .collect()
}

/// The languages as vandorf.toml's tables: `[go] and [rust]`.
fn language_tables(langs: &[Str]) -> String {
    langs
        .iter()
        .map(|l| format!("[{l}]"))
        .collect::<Vec<_>>()
        .join(" and ")
}

/// The declaration with each reference labeled, to write instead. One whose
/// extension was already taken is left out; one whose extension says nothing
/// is labeled `<language>`.
fn corrected(
    keyword: &str,
    at: &Span,
    refs: &[Reference],
    langs: &[Str],
    src: &str,
) -> Option<String> {
    let start = src.get(..at.at as usize)?.rfind(keyword)?;
    let mut out = String::new();
    // Where the last reference kept ends, and whether one after it was left
    // out.
    let mut last: Option<(usize, bool)> = None;
    for (r, lang) in refs.iter().zip(langs) {
        let from = match &r.label {
            OptIdent::Some(l) => l.span.at,
            OptIdent::None => r.span.at,
        } as usize;
        let end = r.span.end as usize;
        if lang.is_empty() && by_extension(&r.file).is_some() {
            last = last.map(|(e, _)| (e, true));
            continue;
        }
        match last {
            None if out.is_empty() => {
                let head = refs.first().map(|f| match &f.label {
                    OptIdent::Some(l) => l.span.at,
                    OptIdent::None => f.span.at,
                })?;
                out.push_str(src.get(start..head as usize)?);
            }
            Some((e, false)) => out.push_str(src.get(e..from)?),
            _ => out.push_str(", "),
        }
        if matches!(r.label, OptIdent::None) {
            let l = if lang.is_empty() { "<language>" } else { lang };
            out.push_str(&format!("{l}: "));
        }
        out.push_str(src.get(from..end)?);
        last = Some((end, false));
    }
    out.push(';');
    if !out.contains('\n') {
        return Some(format!("write: {out}"));
    }
    // Several lines: as they're indented, under the note.
    let line = src[..start].rfind('\n').map_or(0, |i| i + 1);
    let indent = &src[line..start];
    let lines: Vec<String> = out
        .lines()
        .map(|l| format!("    {}", l.strip_prefix(indent).unwrap_or(l)))
        .collect();
    Some(format!("write:\n{}", lines.join("\n")))
}

/// Notes each label that's none of langs, once, where it's first used.
fn unknown_labels(labels: &[Ident], langs: &[Str]) -> Vec<Notice> {
    let mut uses: BTreeMap<&Str, (&Ident, usize)> = BTreeMap::new();
    for l in labels.iter().filter(|l| !langs.contains(&l.name)) {
        uses.entry(&l.name).or_insert((l, 0)).1 += 1;
    }
    let have = language_tables(langs);
    uses.into_iter()
        .map(|(name, (first, n))| Notice {
            level: "note".into(),
            msg: format!("no language in vandorf.toml is called {name}: it has {have}").into(),
            span: first.span.clone(),
            notes: vec![
                format!(
                    "{n} reference{} labeled {name}, which this project doesn't use; if that isn't for another project that shares the file, it's a typo",
                    if n == 1 { " is" } else { "s are" }
                )
                .into(),
            ]
            .into(),
        })
        .collect()
}

/// Says which language each implementation in prog, and each native type's
/// type, is in (ImplRef.lang), for
/// a project with the languages langs. A label says it. Without one:
///
/// - with one language, it's in that one, and an error if the declaration has
///   another for it;
/// - with several, its file's extension still says, for one release, with a
///   warning that shows the declaration to write;
/// - with none (no project, or one that builds nothing), the extension says,
///   and there's no more to tell.
///
/// A native type's extensions never say it: without a label, it's an error with
/// several languages, and in none with none.
///
/// A label that's none of langs is fine, since projects can share a file, but
/// noted. srcs: the program's files' texts, to show declarations.
pub fn resolve_labels(
    prog: Program,
    langs: List<Str>,
    srcs: List<Str>,
) -> Result<LabeledProgram, String> {
    let (mut errors, mut notices, mut labels) = (vec![], vec![], vec![]);
    let mut nodes = prog.nodes.to_vec();
    for n in nodes.iter_mut() {
        let NodeKind::Func(f) = &n.kind else { continue };
        if f.imps.is_empty() {
            continue;
        }
        let refs = references(&f.imps);
        labels.extend(written_labels(&refs));
        let src = srcs.get(n.span.file as usize).map_or("", |s| &**s);
        let shown = super::sema_leaf::qual_name(n.clone())?;
        let r = resolve_refs("func", &shown, &n.span, &refs, &langs, src);
        errors.extend(r.error);
        notices.extend(r.notice);
        let mut f = f.clone();
        f.imps = in_langs(&f.imps, r.langs);
        n.kind = NodeKind::Func(f);
    }
    let mut types = prog.types.to_vec();
    for t in types.iter_mut().filter(|t| !t.imps.is_empty()) {
        let refs = references(&t.imps);
        labels.extend(written_labels(&refs));
        let r = resolve_native(&t.name, &refs, &langs);
        errors.extend(r.error);
        t.imps = in_langs(&t.imps, r.langs);
    }
    if !langs.is_empty() {
        notices.extend(unknown_labels(&labels, &langs));
    }
    let mut prog = prog;
    prog.nodes = nodes.into();
    prog.types = types.into();
    Ok(LabeledProgram {
        prog,
        errors: errors.into(),
        notices: notices.into(),
    })
}
