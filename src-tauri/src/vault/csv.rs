//! Leitura do CSV de senhas que Chrome, Edge, Brave e Firefox exportam.

use super::Login;

/// Divide o CSV em linhas de campos (aspas, vírgulas e quebras de linha dentro de aspas).
fn rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                field.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if field.is_empty() => quoted = true,
            ',' if !quoted => row.push(std::mem::take(&mut field)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            other => field.push(other),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// Logins do arquivo; precisa das colunas `url`, `username` e `password`.
pub fn parse(text: &str) -> Result<Vec<Login>, String> {
    let mut rows = rows(text).into_iter();
    let header: Vec<String> = rows
        .next()
        .ok_or("arquivo vazio")?
        .iter()
        .map(|h| h.trim().to_ascii_lowercase())
        .collect();
    let column = |name: &str| header.iter().position(|h| h == name);
    let (Some(url), Some(user), Some(password)) =
        (column("url"), column("username"), column("password"))
    else {
        return Err("não parece um CSV de senhas (faltam url, username ou password)".into());
    };
    let name = column("name");
    Ok(rows
        .filter_map(|row| {
            let field = |i: usize| row.get(i).cloned().unwrap_or_default();
            let secret = field(password);
            (!secret.is_empty()).then(|| {
                Login::new(
                    name.map(field).unwrap_or_default(),
                    field(url),
                    field(user),
                    secret,
                )
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chrome_export_with_quotes_and_commas() {
        let text = "name,url,username,password,note\r\n\
                    a.com,https://a.com/login,ana,\"s,e\"\"n\nha\",\r\n\
                    vazio,https://b.com,bia,,\r\n";
        let logins = parse(text).unwrap();
        assert_eq!(logins.len(), 1);
        assert_eq!(logins[0].site, "a.com");
        assert_eq!(logins[0].password, "s,e\"n\nha");
    }

    #[test]
    fn firefox_export_takes_the_site_from_the_url() {
        let text = "\"url\",\"username\",\"password\"\n\"https://c.com\",\"u\",\"p\"";
        assert_eq!(parse(text).unwrap()[0].site, "c.com");
    }

    #[test]
    fn other_files_are_refused() {
        assert!(parse("a,b\n1,2").is_err());
        assert!(parse("").is_err());
    }
}
