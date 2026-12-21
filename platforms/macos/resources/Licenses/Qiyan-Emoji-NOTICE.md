# Qiyan Emoji candidates

Source: metasequoiaime/msime-dictionary, release `dict-v2.1.2`, `msime-others.db`.

- URL: https://github.com/metasequoiaime/msime-dictionary/releases/download/dict-v2.1.2/msime-others.db
- Original size: 1,323,008 bytes
- Original SHA-256: `2a53f91302928c47a45eb2f91aac02d17f0c21c354f0c838eaf1584f702d4206`
- Modification: Qiyan retains only `emoji` and `emoji_pinyin`, with a new provenance `metadata` table. Symbol categories and kaomoji are NOT included; the original complete database is not distributed. Emoji, keywords, aliases and ordering in retained rows are unchanged.

Emoji data and English keywords originate in Unicode Emoji and CLDR. See `Unicode-License-V3.txt`. Chinese keyword readings use mozillazg/pinyin-data and python-pinyin overrides under MIT; see `pinyin-data-MIT.txt` and `python-pinyin-MIT.txt`.

License texts were copied without alteration from metasequoiaime/msime commit `48939e0bf2341ceb47064ec1306c98088ca91ad8`, `resources/licenses/`. Upstream provenance: https://github.com/metasequoiaime/msime/blob/48939e0bf2341ceb47064ec1306c98088ca91ad8/docs/third-party.md#词库里要随附全文的-mit-与-apache-20-数据

No Apple font files or Emoji images are bundled. Rendering uses the user's macOS system fonts. Glyph availability depends on the installed macOS version.
