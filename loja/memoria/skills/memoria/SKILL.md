---
name: memoria
description: Use ao começar a trabalhar num projeto e sempre que surgir uma decisão, convenção, pendência ou descoberta que deva ser lembrada em outra conversa. Lê e grava a memória do projeto com o comando leve-memoria.
---

# Memória do projeto

O projeto tem uma memória em `.leve/memoria.md`: anotações curtas, uma por linha, que passam de uma conversa para a outra. O comando `leve-memoria` já está no PATH dos terminais do leve.

## Ao começar

Rode `leve-memoria list` e leve em conta o que estiver anotado. Rode também `leve-memoria -g list`: é a memória geral, com o que vale para todos os projetos da pessoa.

## Ao trabalhar

Anote com `leve-memoria add "<texto>"` quando:

- a pessoa decidir algo que muda como o trabalho deve ser feito;
- você descobrir algo que não está no código e que custou esforço descobrir;
- ficar uma pendência para outra conversa;
- a pessoa pedir para lembrar de algo.

Cada anotação é uma frase completa, que faça sentido sozinha daqui a um mês. Preferência que vale para qualquer projeto vai na memória geral: `leve-memoria -g add "<texto>"`.

Não anote o que o código, o git ou o README já dizem, nem senhas, chaves ou outros segredos.

## Ao arrumar

`leve-memoria busca <texto>` filtra as anotações. Se uma anotação deixou de valer, apague com `leve-memoria rm <número>` (o número é o da lista) e anote a nova.
