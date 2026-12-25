use crate::model::Page;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Options {
    pub page: Option<Page>,
    pub preferences: bool,
}

pub const USAGE: &str = "usage: perch [--tab PAGE] [--preferences]
PAGE is overview, apps, processes, startup, installed, cpu, memory, gpu, disk, network, temperature
or battery";

/// `args` excludes the program name.
pub fn parse<S: AsRef<str>>(args: &[S]) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args.iter().map(AsRef::as_ref);
    while let Some(arg) = args.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) => (flag, Some(value)),
            None => (arg, None),
        };
        match flag {
            "--tab" => {
                let name = inline.or_else(|| args.next()).ok_or("--tab needs a name")?;
                options.page =
                    Some(Page::from_name(name).ok_or_else(|| format!("unknown tab {name:?}"))?);
            }
            "--preferences" if inline.is_none() => options.preferences = true,
            _ => return Err(format!("unknown argument {arg:?}")),
        }
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_flags() {
        let o = parse(&["--tab", "idle", "--preferences"]).unwrap();
        assert_eq!(
            o,
            Options {
                page: Some(Page::Apps),
                preferences: true
            }
        );
        for name in ["overview", "gpu", "temperature", "disk"] {
            let page = parse(&[format!("--tab={name}")]).unwrap().page;
            assert_eq!(page.map(Page::name), Some(name));
        }
    }

    #[test]
    fn rejects_what_it_does_not_know() {
        assert!(parse(&["--tab"]).is_err());
        assert!(parse(&["--tab", "fans"]).is_err());
        assert!(parse(&["--prefs"]).is_err());
    }
}
