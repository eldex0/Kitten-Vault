# Guia do utilizador — Kitten Vault (Rust, 1.0.0)

![Kitten Vault](guide.svg)

O Kitten Vault guarda contas, notas e códigos TOTP num cofre local cifrado. A verificação de atualizações não envia dados do cofre.

## Instalar e abrir

Execute `KittenVault-…-setup-x64.exe`. A instalação é por utilizador por omissão; um administrador pode escolher todos os utilizadores ou `/ALLUSERS`. Os cofres ficam em `%LOCALAPPDATA%\Open Kitten\Kitten Vault\data` após desinstalar. Um ficheiro `.pmvault` abre com duplo clique ou como argumento. `--data-dir PASTA` escolhe a pasta de dados.

## Desbloquear e perfis

Escolha o perfil, introduza a palavra-passe mestra e desbloqueie. O menu Perfis cria um perfil, renomeia o ativo ou altera a palavra-passe mestra. A leitura apenas temporária evita alterações acidentais.

## Contas, notas e pesquisa

Crie uma conta ou nota com «Novo». Pesquise, filtre por categoria, etiqueta ou tipo, ordene, afixe e marque favoritos. A ficha mostra a conta, um gerador de palavras-passe, um utilizador fictício, vários códigos TOTP com rótulo e ícone, modelos de notas, um contador de caracteres e verificação ortográfica local offline.

## Gerador e importação CSV

O gerador ajusta comprimento, dígitos, símbolos e frases (3 a 12 palavras, francês ou inglês) com entropia estimada. O histórico fica em memória e desaparece ao bloquear. A importação CSV associa colunas, memoriza o mapeamento por ficheiro, assinala duplicados e quase duplicados e aplica a retenção de cópias. «Exportar para CSV…» pede confirmação porque o ficheiro contém palavras-passe em texto claro.

## Cópias de segurança

As cópias cifradas estão em `kitten-backups` com um ficheiro testemunho. Crie uma, teste a restauração numa pasta temporária, restaure com o perfil escolhido ou ordene a lista. Também pode guardar, exportar ou sincronizar para uma pasta OneDrive, Nextcloud, USB ou de rede sem substituir ficheiros. A retenção usa número de cópias e dias; as eliminações ficam em `deleted-backups.log`. As cópias automáticas podem estar desativadas, ser diárias ou semanais.

## Relatório de segurança

O relatório local indica palavras-passe vazias, fracas, reutilizadas ou antigas e sites da lista offline de fugas conhecidas. Filtre por motivo ou texto e exporte o relatório em `.txt`.

## Definições e manutenção

As definições cobrem tema, idioma (30 idiomas), bloqueio automático, área de transferência, cópias, lixo, animações e modo compacto. As atualizações automáticas procuram versões estáveis mais recentes no GitHub. A edição instalada aplica a atualização verificada quando fecha o Kitten Vault.

## Segurança e limites

O cofre usa AES-GCM, Argon2id e HKDF. O bloqueio segue a inatividade, o bloqueio de sessão do Windows e a saída da suspensão. A assinatura Authenticode do executável e do instalador requer um certificado não fornecido. Os registos de diagnóstico estão em `%LOCALAPPDATA%\Open Kitten\Kitten Vault\logs`. Autoteste: `kitten-vault.exe --self-test relatorio.json`. Limites: sem auditoria independente, sem leitura de QR TOTP, as cópias antigas mantêm a palavra-passe mestra anterior.
