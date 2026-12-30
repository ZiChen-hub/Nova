//! mcp.json 的模板（%APPDATA%\Shell\mcp.json）。
//!
//! 新装时直接把这份模板写出去：预置两个常用的官方 MCP 服务器（Playwright、Chrome DevTools），
//! 但默认 `enabled: false` —— 不下载、不启动子进程，也不会影响 AI；需要时把对应项的 enabled 改成 true。
//! `_notas` 只是给人看的说明，Shell 的解析器会忽略它。

pub const MODELO_MCP: &str = r#"{
  "servers": {
    "playwright": {
      "command": "npx",
      "args": ["-y", "@playwright/mcp@latest"],
      "env": {},
      "enabled": false
    },
    "chrome-devtools": {
      "command": "npx",
      "args": ["-y", "chrome-devtools-mcp@latest"],
      "env": {},
      "enabled": false
    }
  },
  "_notas": {
    "como_usar": "把某个服务器的 enabled 改成 true 即可启用（需要已安装 Node.js；npx 会自动下载对应的 MCP 服务器）。禁用状态不会启动子进程，也不占用资源。",
    "playwright": "Playwright MCP：用无障碍树操作网页，比截图定位稳定，适合批量浏览器任务。",
    "chrome-devtools": "Chrome DevTools MCP：性能面板、网络请求、控制台日志分析。"
  }
}
"#;

#[cfg(test)]
mod testes {
    #[test]
    fn o_modelo_tem_os_dois_presets_desligados() {
        let t = super::MODELO_MCP;
        assert!(t.contains("\"playwright\""));
        assert!(t.contains("\"chrome-devtools\""));
        // 预设必须默认关闭：新装时不能自动下载/拉起 npx
        assert_eq!(t.matches("\"enabled\": false").count(), 2);
    }
}
