# Material Symbols fonts

The following Google Material Symbols variable fonts and metadata are bundled
from the official Google repository:

- Repository: https://github.com/google/material-design-icons
- Upstream commit: `10ecc14790612ca8fd164e3f4ffe9c16fc50d5b7`
- Source directory: `variablefont/`
- License: Apache License 2.0 (see `assets/symbols/LICENSE` and
  `MaterialSymbols-LICENSE.txt` in this directory)
- Font sources:
  - `MaterialSymbolsOutlined[FILL,GRAD,opsz,wght].ttf` → `MaterialSymbolsOutlined.ttf`
  - `MaterialSymbolsRounded[FILL,GRAD,opsz,wght].ttf` → `MaterialSymbolsRounded.ttf`
  - `MaterialSymbolsSharp[FILL,GRAD,opsz,wght].ttf` → `MaterialSymbolsSharp.ttf`
- Codepoint metadata (identical across all three variants):
  `MaterialSymbolsOutlined.codepoints`, `MaterialSymbolsRounded.codepoints`,
  `MaterialSymbolsSharp.codepoints` in `assets/symbols/`

SHA-256 checksums:

```
f7837ba8573d9a7a74931618ced8307bc81f96d49af296bf6c8052c772ed5282  MaterialSymbolsOutlined.ttf
7e74e36533ccee12c2b81e75bfcf3ccf123d3bb7e7e46d65d94445f23db0c97c  MaterialSymbolsRounded.ttf
1fd72f99ec1f44ec461c74f99341c1dcfa8c140d7087a2902e747d4ee01e379b  MaterialSymbolsSharp.ttf
a7404d9e5a1b63f496cf05ace45d386075886b5a7f123fba9f29527cb6006fde  MaterialSymbolsOutlined.codepoints
```

The variable fonts expose the official `FILL`, `GRAD`, `opsz` and `wght`
axes; libglint renders icon glyphs directly from these fonts through Skrifa
outlines so variant, fill, weight and optical size can all be selected.
