#!/bin/sh
# Tela de exemplo: lista anotações de .leve/anotacoes.txt e deixa acrescentar uma.
# A saída é o JSON que o leve desenha. Linhas com aspas ou barra invertida são puladas,
# para o JSON continuar válido sem depender de outro programa.
f="$LEVE_ROOT/.leve/anotacoes.txt"
mkdir -p "$LEVE_ROOT/.leve" && touch "$f"
eu="sh \\\"\$LEVE_EXT_DIR/tela.sh\\\""
case "$1" in
  nova) [ -n "$LEVE_CAMPO_NOTA" ] && printf '%s\n' "$LEVE_CAMPO_NOTA" >> "$f" ;;
  fechar) echo "anotações guardadas em .leve/anotacoes.txt"; exit 0 ;;
esac
printf '{"title":"Anotações do projeto","items":['
printf '{"type":"text","text":"Escreva uma anotação e tecle Enter."}'
grep -v '["\\]' "$f" | while IFS= read -r linha; do
  [ -n "$linha" ] && printf ',{"type":"card","text":"%s","class":"exemplo-nota"}' "$linha"
done
printf ',{"type":"field","name":"nota","label":"Nova anotação"}'
printf ',{"type":"button","text":"Acrescentar","run":"%s nova"}' "$eu"
printf ',{"type":"button","text":"Fechar","run":"%s fechar"}' "$eu"
printf ']}\n'
