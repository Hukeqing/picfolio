use std::collections::BTreeMap;

pub type CredentialFields = BTreeMap<String, String>;

pub fn cookie_header(fields: &CredentialFields) -> Result<String, &'static str> {
    if fields.is_empty() || fields.len() > 100 {
        return Err("Invalid Cookie fields");
    }
    let mut length = 0;
    for (name, value) in fields {
        if name.is_empty()
            || name.len() > 256
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
            || !value
                .bytes()
                .all(|b| b.is_ascii_graphic() && !b"\";,\\".contains(&b))
        {
            return Err("Invalid Cookie name or value");
        }
        length += name.len() + value.len() + 3;
    }
    if length > 16384 {
        return Err("Cookie header is too large");
    }
    Ok(fields
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; "))
}

pub fn parse_cookie_header(input: &str) -> Result<CredentialFields, &'static str> {
    if input.len() > 16384 || input.bytes().any(|b| b.is_ascii_control()) {
        return Err("Invalid Cookie header");
    }
    let mut fields = CredentialFields::new();
    for pair in input.trim().split(';') {
        let (name, value) = pair.trim().split_once('=').ok_or("Invalid Cookie header")?;
        if fields.insert(name.to_owned(), value.to_owned()).is_some() {
            return Err("Duplicate Cookie name");
        }
    }
    cookie_header(&fields)?;
    Ok(fields)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn cookie_pairs_preserve_equals_and_empty_values_but_reject_injection_and_duplicates() {
        let fields = parse_cookie_header("PHPSESSID=test; device_token=a=b==; empty=").unwrap();
        assert_eq!(fields["device_token"], "a=b==");
        assert_eq!(
            parse_cookie_header(&cookie_header(&fields).unwrap()).unwrap(),
            fields
        );
        for bad in [
            "a=1; a=2",
            "a=1\r\nHost:bad",
            "bad name=value",
            "a=one,two",
            "a=one\\two",
        ] {
            assert!(parse_cookie_header(bad).is_err());
        }
    }
}
