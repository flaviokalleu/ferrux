# Aviso de licença: vetores de teste do Zapo

O arquivo `zapo_codec_golden.tsv` deriva de `src/transport/binary/__tests__/codec-golden.json` do
repositório vinikjkkj/zapo, commit bcc917ef6d396bcf356e69d19ac8f1ee5bdceb23, distribuído sob a licença abaixo.

```
MIT License

Copyright (c) 2026 vinikjkkj <contact@vinicius.email>

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## Vetores zlib

`zlib_nested_children.bin` comprime, com o `zlib` do Python (biblioteca zlib independente do Ferrux e da
`miniz_oxide`), o nó "nested children" acima. `zlib_16mib_zeros.bin` e `zlib_16mib_mais1_zeros.bin`
comprimem 16 MiB e 16 MiB + 1 byte de zeros. Comando: `zlib.compress(dados, nível)` com zlib 1.3.
