pub(super) fn error_page(message: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html>
<head>
<meta charset="utf-8">
<title>LidPush - Error</title>
<style>
* {{ margin: 0; padding: 0; box-sizing: border-box; }}
body {{ background: #080812; color: #e4e4f4; font-family: system-ui; display: flex; align-items: center; justify-content: center; height: 100vh; }}
.card {{ background: #0f0f1e; border: 1px solid #24244a; border-radius: 16px; padding: 40px; text-align: center; max-width: 360px; }}
h1 {{ font-size: 22px; margin-bottom: 8px; color: #fa6d6d; }}
p {{ color: #7a7aaa; font-size: 14px; margin-top: 8px; }}
</style>
</head>
<body>
<div class="card"><h1>Authentication Failed</h1><p>{}</p></div>
</body>
</html>"#,
        message
    )
}
