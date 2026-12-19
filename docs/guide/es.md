# Guía del usuario — Kitten Vault (Rust, 1.0.0)

![Kitten Vault](guide.svg)

Kitten Vault guarda cuentas, notas y códigos TOTP en una bóveda local cifrada. Las comprobaciones de actualizaciones no envían datos de la bóveda.

## Instalar y abrir

Ejecute `KittenVault-…-setup-x64.exe`. La instalación es por usuario por defecto; un administrador puede elegir todos los usuarios o `/ALLUSERS`. Las bóvedas quedan en `%LOCALAPPDATA%\Open Kitten\Kitten Vault\data` tras desinstalar. Un archivo `.pmvault` se abre con doble clic o como argumento. `--data-dir CARPETA` elige la carpeta de datos.

## Desbloquear y perfiles

Elija el perfil, escriba la contraseña maestra y desbloquee. El menú Perfiles crea un perfil, renombra el activo o cambia la contraseña maestra. El modo de solo lectura temporal evita cambios accidentales.

## Cuentas, notas y búsqueda

Cree una cuenta o nota con «Nuevo». Busque, filtre por categoría, etiqueta o tipo, ordene, fije y marque favoritos. La ficha muestra la cuenta, un generador de contraseñas, un usuario ficticio, varios códigos TOTP con etiqueta e icono, plantillas de notas, un contador de caracteres y corrección ortográfica local sin conexión.

## Generador e importación CSV

El generador ajusta longitud, dígitos, símbolos y frases (3 a 12 palabras, francés o inglés) con entropía estimada. Su historial queda en memoria y desaparece al bloquear. La importación CSV asocia columnas, recuerda el mapeo por archivo, señala duplicados y casi duplicados y aplica la retención de copias. «Exportar a CSV…» pide confirmación porque el archivo contiene contraseñas en claro.

## Copias de seguridad

Las copias cifradas están en `kitten-backups` con un archivo testigo. Créela, pruebe su restauración en una carpeta temporal, restaure con el perfil elegido u ordene la lista. También puede guardar, exportar o sincronizar a una carpeta OneDrive, Nextcloud, USB o de red sin sobrescribir archivos. La retención usa número de copias y días; las eliminaciones se registran en `deleted-backups.log`. Las copias automáticas pueden estar desactivadas, ser diarias o semanales.

## Informe de seguridad

El informe local indica contraseñas vacías, débiles, reutilizadas o antiguas y sitios de la lista sin conexión de fugas conocidas. Filtre por motivo o texto y exporte el informe a `.txt`.

## Ajustes y mantenimiento

Los ajustes cubren tema, idioma (30 idiomas), bloqueo automático, portapapeles, copias, papelera, animaciones y modo compacto. Las actualizaciones automáticas buscan versiones estables nuevas en GitHub. La edición instalada aplica la actualización verificada al cerrar Kitten Vault.

## Seguridad y límites

La bóveda usa AES-GCM, Argon2id y HKDF. El bloqueo sigue la inactividad, el bloqueo de sesión de Windows y la salida de suspensión. La firma Authenticode del ejecutable y del instalador requiere un certificado no incluido. Los registros de diagnóstico están en `%LOCALAPPDATA%\Open Kitten\Kitten Vault\logs`. Autoprueba: `kitten-vault.exe --self-test informe.json`. Límites: sin auditoría independiente, sin escaneo QR TOTP, las copias antiguas conservan su contraseña maestra anterior.
