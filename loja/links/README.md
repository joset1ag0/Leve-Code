# links

Extensão do leve que guarda links para ver depois.

No leve, Ctrl-A `k` mostra três comandos: salvar um link, ver os salvos e abrir um salvo. Ao salvar sem dizer o endereço, o comando oferece o que estiver na área de transferência.

Nos terminais do leve o mesmo vale pelo comando `leve-link`:

```
leve-link add https://exemplo.com Página de exemplo
leve-link list            # ou: leve-link list exemplo
leve-link open 2
leve-link rm 2
```

Os links ficam em `~/.local/share/leve/links.tsv`, um por linha: data, endereço, título e pasta do projeto em que foi salvo.

A skill `salvar-link` (ligue em Ctrl-A `s`) ensina o Claude a salvar e a consultar os links quando você pedir.
