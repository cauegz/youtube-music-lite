# Documentação de Implementação — YTM-Lite

Este diretório contém as decisões arquiteturais consolidadas e o plano de desenvolvimento dividido em partes independentes e incrementais para guiar os agentes de implementação.

> [!IMPORTANT]
> Leia [AGENTS.md](../AGENTS.md) e [decisoes-arquitetura.md](./decisoes-arquitetura.md) antes de iniciar qualquer parte. Todas as invariantes multiplataforma (Windows + Linux), o uso exclusivo de `eframe`/`glow` e o modelo assíncrono não-bloqueante são obrigatórios.

## Ordem de Execução Recomendada

| Parte | Escopo | Módulos Principais | Dependências |
| :--- | :--- | :--- | :--- |
| [Parte 1](./parte-1-fundacao-models-config.md) | Fundação, Modelos, Config e Descoberta de Binários | `Cargo.toml`, `src/models.rs`, `src/config.rs`, `src/main.rs` (esqueleto) | — |
| [Parte 2](./parte-2-ipc-mpv.md) | Gerenciador do `mpv` e Cliente IPC Assíncrono | `src/mpv.rs` | Parte 1 |
| [Parte 3](./parte-3-ytdlp-cache-busca.md) | Extração de Biblioteca, Playlists, Busca e Cache | `src/ytdlp.rs`, `src/config.rs` (cache) | Parte 1 |
| [Parte 4](./parte-4-ui-e-integracao.md) | Interface `egui`, Fila de Reprodução e Integração | `src/ui.rs`, `src/main.rs` | Partes 1, 2 e 3 |
| [Parte 5](./parte-5-otimizacao-e-empacotamento.md) | Otimização de Memória, Testes e Empacotamento | `Cargo.toml`, testes e build release | Partes 1–4 |

## Paralelismo Entre Agentes
- Após concluir a **Parte 1** (contratos em `models.rs` e `config.rs`), a **Parte 2** (`src/mpv.rs`) e a **Parte 3** (`src/ytdlp.rs`) podem ser desenvolvidas em paralelo por agentes distintos.
- A **Parte 4** integra os canais `AppCommand` e `UiEvent` na interface e no loop do `tokio`.
- A **Parte 5** valida o binário `release`, consumo de RAM e comportamento no Windows e Linux.
