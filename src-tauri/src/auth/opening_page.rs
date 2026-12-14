pub(super) fn opening_page(username: Option<&str>) -> String {
    let site = crate::SITE_URL
        .get()
        .cloned()
        .unwrap_or_else(|| "https://lidpush.onrender.com".to_string());
    let redirect = format!(
        "{}?auth=success&open=app&username={}",
        site,
        urlencoding::encode(username.unwrap_or("Developer"))
    );
    format!(
        r#"<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<title>LidPush - Authenticated</title>
<style>
* {{ margin: 0; padding: 0; box-sizing: border-box; }}
body {{ background: #080812; color: #e4e4f4; font-family: system-ui; display: flex; align-items: center; justify-content: center; height: 100vh; }}
.card {{ background: #0f0f1e; border: 1px solid #24244a; border-radius: 16px; padding: 40px; text-align: center; max-width: 360px; }}
h1 {{ font-size: 22px; margin-bottom: 8px; color: #38e5a0; }}
p {{ color: #7a7aaa; font-size: 14px; }}
</style>
</head>
<body>
<div class="card"><h1>Authentication received</h1><p>Opening LidPush…</p></div>
<script>
window.close();
setTimeout(function () {{ location.replace({:?}); }}, 250);
</script>
</body>
</html>"#,
        redirect
    )
}
