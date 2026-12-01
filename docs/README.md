# 🎵 YTM-Lite

Player de áudio desktop nativo e ultraleve para **Windows** e **Linux**, focado em reproduzir playlists públicas, privadas e faixas offline do **YouTube Music Premium** sem o peso de um navegador web ou WebView.

---

## ✨ Recursos Principais

- **Ultraleve e Nativo:** Interface construída em Rust com `eframe`/`egui` (`glow`/OpenGL), sem `wgpu`, Electron ou WebViews.
- **Interface Moderna e Virtualizada:** Tema escuro inspirado no YouTube Music com ícones vetoriais nativos (`egui::Painter`), abas segmentadas (`Playlists`, `Faixas`, `Baixadas`, `Busca`), listas em cards virtualizados e gavetas retráteis para configuração de **Cookies** e adição de **+ URL**.
- **Playlists do Usuário e URLs Manuais:** Sincronização da biblioteca autenticada do YouTube Music via cookies (com autodetecção de `cookies.txt` ao lado do executável ou no diretório de dados), além de suporte a playlists adicionadas manualmente por URL.
- **Downloads e Reprodução Offline:** Download de playlists via `yt-dlp` para `Music/ytm-lite`, organizados por pasta, com aba dedicada **Baixadas**, leitura de duração em arquivos locais e reprodução offline automática quando a faixa já está em disco.
- **Busca Integrada:** Filtro instantâneo na lista atual (playlists, faixas ou pastas baixadas) e busca direta no YouTube Music via `yt-dlp`.
- **Player Completo:** Controles de Play/Pause, Próxima/Anterior, barra de progresso interativa com *seek*, *Shuffle*, *Repeat* (`Off` / `All` / `One`) e controle de Volume.
- **Cache Local, Logs e Config Portátil:** Abertura instantânea com cache local (`cache.json`), registro de eventos em `ytm-lite.log` e suporte a configuração portátil (`config.json` ao lado do executável) ou no diretório padrão do sistema operacional.
- **Multiplataforma:** Suporte a **Windows 10/11** (Named Pipes, ocultação de console e ícone embutido no `.exe`) e **Linux** X11/Wayland (Unix Domain Sockets).

---

## 🛠️ Stack Tecnológica

| Componente | Tecnologia |
| :--- | :--- |
| **Linguagem** | Rust (Edition 2024) |
| **Interface (GUI)** | `eframe` / `egui` `0.38.0` (backend `glow` OpenGL) |
| **Runtime Assíncrono** | `tokio` |
| **Áudio & Streaming** | `mpv` (headless via IPC JSON) |
| **Metadados, Busca & Download** | `yt-dlp` (`--flat-playlist --dump-single-json` e download `bestaudio`) |
| **Recursos Windows** | `winresource` (`build.rs` com ícone embutido) |

---

## 📋 Pré-requisitos

Certifique-se de ter os binários abaixo instalados no `PATH` do sistema (ou colocados na mesma pasta do executável):

- **[mpv](https://mpv.io/)** — responsável pela decodificação e reprodução de áudio.
- **[yt-dlp](https://github.com/yt-dlp/yt-dlp)** — responsável pela extração de playlists, metadados, busca e downloads.
- **Cookies (opcional para conteúdo público, necessário para biblioteca privada):** arquivo `cookies.txt` exportado da sua conta ou integração via navegador (`browser:firefox` / `browser:chrome`).

---

## 🚀 Instalação Rápida

> **Nota sobre dependências:** o instalador não embute `mpv` nem `yt-dlp`. Ambos os instaladores verificam se eles já existem no `PATH` e oferecem/executam a instalação automática via `winget` (Windows) ou gerenciador de pacotes da distribuição (Linux).

### Windows (Instalador Clássico)
1. Baixe o instalador `ytm-lite-setup-*.exe` na página de [Releases](https://github.com/cauegz/youtube-music-lite/releases) e siga o assistente.
2. Para gerar o instalador `.exe` a partir do código-fonte (usando [Inno Setup 6](https://jrsoftware.org/isinfo.php)):
   ```powershell
   cargo build --release
   iscc packaging\windows\ytm-lite.iss
   ```
   O instalador será gerado em `target\installer\ytm-lite-setup-0.1.0-win64.exe`.

### Linux (`.sh`)
Instale o binário mais recente da Release, o ícone, o atalho de menu (`.desktop`) e as dependências (`mpv` e `yt-dlp`) com um comando:
```bash
curl -fsSL https://raw.githubusercontent.com/cauegz/youtube-music-lite/main/install.sh | bash
```

---

## 🛠️ Como Compilar Manualmente

```bash
# Modo de desenvolvimento
cargo run

# Executar testes unitários
cargo test

# Build otimizado (release)
cargo build --release
```

---

## 📁 Estrutura do Projeto

```text
build.rs         # Incorpora o ícone da aplicação no executável Windows
assets/          # Ícones da aplicação (ytm-lite.png / ytm-lite.ico)
src/
├── main.rs      # Inicialização do runtime tokio, janela eframe e worker assíncrono
├── models.rs    # Structs de domínio, comandos e eventos entre UI e backend
├── config.rs    # Descoberta de binários, config/cache, autodetecção de cookies e faixas baixadas
├── logger.rs    # Logger simples em arquivo (ytm-lite.log) com rotação
├── mpv.rs       # Ciclo de vida do processo mpv e cliente IPC (Named Pipe / Unix Socket)
├── ytdlp.rs     # Extração assíncrona de biblioteca, playlists, busca e downloads
└── ui.rs        # Interface egui moderna (tema escuro, ícones vetoriais, abas e player)
```
