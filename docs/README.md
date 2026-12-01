# 🎵 YTM-Lite

Player de áudio desktop nativo e ultraleve para **Windows** e **Linux**, focado em reproduzir playlists públicas e privadas do **YouTube Music Premium** sem o peso de um navegador web ou WebView.

---

## ✨ Recursos Principais

- **Ultraleve e Nativo:** Interface construída em Rust com `eframe`/`egui` (`glow`/OpenGL), sem `wgpu`, Electron ou WebViews.
- **Playlists do Usuário:** Carregamento da biblioteca autenticada do YouTube Music via cookies, além de suporte a playlists adicionadas manualmente por URL.
- **Busca Integrada:** Filtro instantâneo na playlist atual e busca direta no YouTube Music via `yt-dlp`.
- **Player Completo:** Controles de Play/Pause, Próxima/Anterior, Barra de Progresso interativa, *Shuffle*, *Repeat* (`Off` / `All` / `One`) e Volume.
- **Cache Local e Config Portátil:** Abertura instantânea com cache local das playlists e suporte a configuração portátil ou no diretório padrão do sistema operacional.
- **Multiplataforma:** Suporte a **Windows 10/11** (Named Pipes + ocultação de console) e **Linux** X11/Wayland (Unix Domain Sockets).

---

## 🛠️ Stack Tecnológica

| Componente | Tecnologia |
| :--- | :--- |
| **Linguagem** | Rust (Edition 2024) |
| **Interface (GUI)** | `eframe` / `egui` `0.38.0` (backend `glow` OpenGL) |
| **Runtime Assíncrono** | `tokio` |
| **Áudio & Streaming** | `mpv` (headless via IPC JSON) |
| **Metadados & Busca** | `yt-dlp` (`--flat-playlist --dump-single-json`) |

---

## 📋 Pré-requisitos

Certifique-se de ter os binários abaixo instalados no `PATH` do sistema (ou colocados na mesma pasta do executável):

- **[mpv](https://mpv.io/)** — responsável pela decodificação e reprodução de áudio.
- **[yt-dlp](https://github.com/yt-dlp/yt-dlp)** — responsável pela extração de playlists, metadados e busca.
- **Cookies (opcional para conteúdo público, necessário para biblioteca privada):** arquivo `cookies.txt` exportado da sua conta ou, no Linux, integração via navegador (`browser:firefox` / `browser:chrome`).

---

## 🚀 Como Compilar e Executar

```bash
# Modo de desenvolvimento
cargo run

# Build otimizado (release)
cargo build --release
```

---

## 📁 Estrutura do Projeto

```text
src/
├── main.rs      # Inicialização do runtime tokio, janela eframe e loop principal
├── models.rs    # Structs de domínio, comandos e eventos entre UI e backend
├── config.rs    # Descoberta de binários, config.json (portátil/SO) e cache.json
├── mpv.rs       # Ciclo de vida do processo mpv e cliente IPC (Pipe / Socket)
├── ytdlp.rs     # Extração assíncrona de biblioteca, playlists e busca no YTM
└── ui.rs        # Interface egui (Playlists, Faixas, Busca e Player fixo)
```

---

## 📚 Documentação de Desenvolvimento

Para detalhes técnicos e plano de implementação dividido por etapas:

1. [Decisões de Arquitetura](./decisoes-arquitetura.md)
2. [Parte 1 — Fundação, Modelos e Configuração](./parte-1-fundacao-models-config.md)
3. [Parte 2 — Gerenciador do `mpv` e IPC Assíncrono](./parte-2-ipc-mpv.md)
4. [Parte 3 — Extração com `yt-dlp`, Cache e Busca](./parte-3-ytdlp-cache-busca.md)
5. [Parte 4 — Interface `egui` e Integração](./parte-4-ui-e-integracao.md)
6. [Parte 5 — Otimização, Testes e Empacotamento](./parte-5-otimizacao-e-empacotamento.md)
