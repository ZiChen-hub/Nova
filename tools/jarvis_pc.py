#!/usr/bin/env python3
"""Ponte entre o Jarvis do Nova e o hub local do Stormrider (visao + mouse/teclado no Windows).

Uso: <python da venv do Stormrider> jarvis_pc.py <pc_ferramenta>
Os argumentos JSON chegam pela entrada padrao (UTF-8); a saida e o texto da ferramenta.
Ferramentas: pc_state, pc_tree, pc_read, pc_find, pc_act, pc_do (mapeadas para reflex_*).
"""
import json
import sys

TOOLS = {
    "pc_state": "reflex_state",
    "pc_tree": "reflex_tree",
    "pc_read": "reflex_read",
    "pc_find": "reflex_find",
    "pc_act": "reflex_act",
    "pc_do": "reflex_do",
    "pc_control": "reflex_control",
}


def main() -> int:
    try:
        sys.stdout.reconfigure(encoding="utf-8", errors="replace", newline="\n")
        sys.stdin.reconfigure(encoding="utf-8", errors="replace")
    except Exception:
        pass

    if len(sys.argv) < 2:
        print(json.dumps({"ok": False, "error": "uso: jarvis_pc.py <pc_ferramenta>"}))
        return 2

    public_name = sys.argv[1].strip()
    name = TOOLS.get(public_name, public_name)
    raw = sys.stdin.read().strip()
    try:
        args = json.loads(raw) if raw else {}
    except Exception as exc:
        print(json.dumps({"ok": False, "error": "JSON invalido: %s" % exc}, ensure_ascii=False))
        return 2
    if not isinstance(args, dict):
        args = {}

    try:
        import reflex_mcp
    except Exception as exc:
        print(json.dumps({"ok": False, "error": "Stormrider nao instalado (%s: %s)" % (type(exc).__name__, exc)}, ensure_ascii=False))
        return 1

    try:
        res = reflex_mcp.call_tool(name, args)
    except Exception as exc:
        print(json.dumps({"ok": False, "error": "%s: %s" % (type(exc).__name__, exc)}, ensure_ascii=False))
        return 1

    parts = []
    for block in (res or {}).get("content", []):
        if isinstance(block, dict):
            if block.get("type") == "text":
                parts.append(str(block.get("text", "")))
            elif block.get("type") == "image":
                parts.append("[imagem omitida]")
    out = "\n".join(p for p in parts if p)
    if not out:
        out = json.dumps(res, ensure_ascii=False)
    print(out)
    return 1 if (res or {}).get("isError") else 0


if __name__ == "__main__":
    sys.exit(main())
