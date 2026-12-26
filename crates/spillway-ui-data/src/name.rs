use crate::Error;

/// The name of an environment, with the rule of the client's list: `local`, or lowercase
/// letters, digits and `-`, not starting with `-`.
pub fn environment(name: &str) -> Result<&str, Error> {
    let good = !name.is_empty()
        && name.len() <= 63
        && !name.starts_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if good {
        Ok(name)
    } else {
        Err(Error::Invalid("refused environment name".into()))
    }
}

/// The identifier of a notification: opaque, short, printable.
pub fn notification(id: &str) -> Result<&str, Error> {
    if !id.is_empty() && id.len() <= 200 && !id.chars().any(char::is_control) {
        Ok(id)
    } else {
        Err(Error::Invalid("refused notification identifier".into()))
    }
}

/// `owner/repo`, as GitHub names a repository.
pub fn repository(name: &str) -> Result<&str, Error> {
    let part = |text: &str| {
        !text.is_empty()
            && text.len() <= 100
            && text
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    };
    match name.split_once('/') {
        Some((owner, repo)) if part(owner) && part(repo) => Ok(name),
        _ => Err(Error::Invalid("refused repository name".into())),
    }
}
