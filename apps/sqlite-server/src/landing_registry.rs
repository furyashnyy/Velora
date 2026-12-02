//! Compact, public, read-only view of the simulation's currency registry.
use super::*;

const LIMIT: i64 = 8;

fn escape_text(raw: &str) -> String {
    let mut safe = String::new();
    for c in raw.chars() {
        match c {
            '&' => safe.push_str("&amp;"),
            '<' => safe.push_str("&lt;"),
            '>' => safe.push_str("&gt;"),
            '"' => safe.push_str("&quot;"),
            '\'' => safe.push_str("&#39;"),
            c => safe.push(c),
        }
    }
    safe
}

pub(crate) async fn render(db: &SqlitePool) -> String {
    let query = sqlx::query_as::<_, (String, String, Option<String>)>(
        "SELECT c.code, c.name, (SELECT i.name FROM institutions i
          WHERE i.currency=c.code AND i.kind='central_bank' ORDER BY i.id LIMIT 1)
         FROM currencies c ORDER BY c.code LIMIT ?",
    )
    .bind(LIMIT + 1)
    .fetch_all(db);
    match tokio::time::timeout(Duration::from_millis(650), query).await {
        Ok(Ok(rows)) if rows.is_empty() => {
            "<p class=\"registry-note\">В реестре ещё нет валют.</p>".into()
        }
        Ok(Ok(rows)) => {
            let more = rows.len() > LIMIT as usize;
            let mut list = String::from("<ul class=\"currency-list\" aria-label=\"Валюты Velora\">");
            for (index, (code, name, issuer)) in rows.into_iter().take(LIMIT as usize).enumerate() {
                let code = escape_text(code.strip_prefix("SIM:").unwrap_or(&code));
                let name = escape_text(&name);
                list.push_str(&format!("<li><span>{:02}</span><strong>{code}</strong><div><b>{name}</b>", index + 1));
                if let Some(issuer) = issuer {
                    list.push_str(&format!("<small>{}</small>", escape_text(&issuer)));
                }
                list.push_str("</div></li>");
            }
            list.push_str("</ul>");
            if more {
                list.push_str("<p class=\"registry-note\">На главной показаны первые 8 валют. Полный список доступен в реестре.</p>");
            }
            list
        }
        _ => "<p class=\"registry-note\">Реестр валют временно недоступен. Остальные разделы работают.</p>".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_in_public_names_are_escaped() {
        assert_eq!(escape_text("<&\"'Пример>"), "&lt;&amp;&quot;&#39;Пример&gt;");
    }
}
