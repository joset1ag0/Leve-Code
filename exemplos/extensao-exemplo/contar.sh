#!/bin/sh
# Comando da extensão de exemplo. O leve passa três variáveis:
#   LEVE_ROOT     pasta do projeto aberto
#   LEVE_FILE     arquivo da aba ativa (ou o selecionado na árvore); pode vir vazio
#   LEVE_EXT_DIR  pasta desta extensão
if [ -z "$LEVE_FILE" ] || [ ! -f "$LEVE_FILE" ]; then
    echo "Abra um arquivo antes de rodar este comando."
    exit 1
fi
linhas=$(wc -l < "$LEVE_FILE")
palavras=$(wc -w < "$LEVE_FILE")
echo "$LEVE_FILE"
echo "$linhas linhas, $palavras palavras"
