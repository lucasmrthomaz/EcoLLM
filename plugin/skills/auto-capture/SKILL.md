---
name: auto-capture
description: Captura contínua de Skills, Hooks, Rules e Plugins reutilizáveis durante sessões (estilo /learn + /grill-me), com checagem de duplicatas, escopo inteligente e economia de tokens.
---

# Auto-Capture (`Skill` / `Hook` / `Rule` / `Plugin`)

Protocolo para transformar aprendizados, setups e guardrails recorrentes em customizações reutilizáveis no Antigravity sem poluir a configuração ou inflar o contexto.

## Quando Capturar

- **Workflows reutilizáveis**: sequências de build, deploy, debug, migração ou integração que serão repetidas.
- **Setups não triviais / Quirks**: variáveis, flags ou workarounds descobertos após tentativa e erro.
- **Guardrails determinísticos**: validações, formatações ou bloqueios automáticos que devem rodar em eventos de ferramenta/ciclo de vida.
- **Preferências recorrentes**: padrões de arquitetura, estilo ou revisão corrigidos pelo usuário.

## O que Criar

| Necessidade | Tipo | Observação de Tokens / Contrato |
| :--- | :--- | :--- |
| Procedimento sob demanda | **Skill** (`skills/<name>/SKILL.md`) | *Progressive disclosure*: só carrega quando ativada. |
| Automação/gate determinístico | **Hook** (`hooks.json`) | Contrato `camelCase` estrito (protojson); rápido (`<10ms` ideal). |
| Restrição curta sempre ativa | **Rule** (`AGENTS.md` / `rules/*.md`) | Manter ultra-enxuta; evitar regras longas `always_on`. |
| Conjunto coeso de vários itens | **Plugin** (`plugins/<name>/`) | Empacota skills, rules, hooks e MCP com toggle único. |

## Escopo Inteligente

- **Global (`~/.gemini/config/`)**: padrões úteis em qualquer projeto (skills gerais, diretrizes universais).
- **Workspace (`.agents/`)**: convenções, scripts ou hooks específicos do repositório atual.
- **Plugin (`~/.gemini/config/plugins/<name>/`)**: quando um domínio agrupa múltiplos artefatos (ex.: skill + hook + rule).

## Protocolo de Execução (`/learn` + `/grill-me`)

1. **Deduplicar primeiro**: verifique `~/.gemini/config/` (skills/rules/plugins) e `.agents/` no workspace. Se já existir artefato equivalente, proponha **atualizar** em vez de criar um novo.
2. **Esclarecer ambiguidades (estilo `/grill-me`)**: se houver dúvida real de escopo (Global vs Workspace), gatilho ou nível de bloqueio (especialmente em Hooks), faça **uma pergunta por vez** via `ask_question` com opção recomendada.
3. **Propor com resumo + confirmação rápida**: apresente tipo, nome, escopo e resumo em 2–4 linhas antes de gravar (dispensável apenas se o usuário já tiver pedido explicitamente para salvar direto).
4. **Gravar enxuto e portável**:
   - `SKILL.md`: YAML frontmatter válido (`name`, `description`) e instruções objetivas.
   - `hooks.json`: chaves em `camelCase` estrito; caminhos relativos (`./...` ou `bin\...`) ou variáveis dinâmicas (`$env:USERPROFILE`, `%USERPROFILE%`, `$HOME`, `PLUGIN_ROOT`, `PLUGIN_DATA`). **Nunca** use caminhos com nome de usuário fixo.
5. **Validar e reportar**: valide JSON/YAML após gravar (ex.: parse de `hooks.json`) e informe o link clicável do arquivo criado/atualizado.
