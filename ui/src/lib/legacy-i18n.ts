import type { Lang } from "./i18n";

type Translation = readonly [en: string, pt: string, es: string, de: string];

/**
 * Compatibility dictionary for labels that predate the key-based i18n store.
 * It is applied to rendered text nodes/attributes, so modal windows and
 * dynamically inserted controls are translated too.
 */
const PHRASES: Record<string, Translation> = {
  "Открыть": ["Open", "Abrir", "Abrir", "Öffnen"],
  "Сменить тему": ["Change theme", "Mudar tema", "Cambiar tema", "Design ändern"],
  "Пароли хранятся в": ["Passwords are stored in", "As palavras-passe são guardadas em", "Las contraseñas se guardan en", "Passwörter werden gespeichert in"],
  "и никогда не пишутся в SQLite, архив или логи.": ["and are never written to SQLite, the archive or logs.", "e nunca são escritas em SQLite, no arquivo ou nos registos.", "y nunca se escriben en SQLite, el archivo ni los registros.", "und werden nie in SQLite, Archiv oder Logs geschrieben."],
  "Импортируйте CSV/TSV или добавьте ящик вручную.": ["Import CSV/TSV or add an account manually.", "Importe CSV/TSV ou adicione uma conta manualmente.", "Importe CSV/TSV o añada una cuenta manualmente.", "CSV/TSV importieren oder ein Konto manuell hinzufügen."],
  "Писем": ["Messages", "Mensagens", "Mensajes", "Nachrichten"],
  "Объём писем": ["Mail size", "Tamanho do correio", "Tamaño del correo", "E-Mail-Größe"],
  "Последний бэкап": ["Last backup", "Última cópia", "Última copia", "Letzte Sicherung"],
  "включён": ["enabled", "ativado", "activado", "aktiviert"],
  "выключен": ["disabled", "desativado", "desactivado", "deaktiviert"],
  "пароль есть": ["password set", "palavra-passe definida", "contraseña definida", "Passwort gesetzt"],
  "Удалить": ["Delete", "Eliminar", "Eliminar", "Löschen"],
  "Для Яндекса типы паролей: Почта → «Почта», Файлы → «Файлы», Контакты → «Контакты»,": ["Yandex password types: Mail → “Mail”, Files → “Files”, Contacts → “Contacts”,", "Tipos de palavra-passe Yandex: Correio → «Correio», Ficheiros → «Ficheiros», Contactos → «Contactos»,", "Tipos de contraseña de Yandex: Correo → «Correo», Archivos → «Archivos», Contactos → «Contactos»,", "Yandex-Passworttypen: E-Mail → „E-Mail“, Dateien → „Dateien“, Kontakte → „Kontakte“,"],
  "Календарь → «Календарь». Ссылка:": ["Calendar → “Calendar”. Link:", "Calendário → «Calendário». Ligação:", "Calendario → «Calendario». Enlace:", "Kalender → „Kalender“. Link:"],
  "Архив": ["Archive", "Arquivo", "Archivo", "Archiv"],
  "Просмотр, поиск и выборочное восстановление сохранённых данных": ["Browse, search and selectively restore archived data", "Ver, pesquisar e restaurar dados arquivados", "Ver, buscar y restaurar datos archivados", "Archivierte Daten ansehen, durchsuchen und wiederherstellen"],
  "Переиндексировать": ["Reindex", "Reindexar", "Reindexar", "Neu indexieren"],
  "Юр. удержание": ["Legal hold", "Retenção legal", "Retención legal", "Legal Hold"],
  "Снять удержание": ["Release hold", "Libertar retenção", "Liberar retención", "Hold aufheben"],
  "Восстановить выбранные": ["Restore selected", "Restaurar selecionados", "Restaurar seleccionados", "Ausgewählte wiederherstellen"],
  "Ящик": ["Account", "Conta", "Cuenta", "Konto"],
  "Тип": ["Type", "Tipo", "Tipo", "Typ"],
  "Поиск": ["Search", "Pesquisar", "Buscar", "Suchen"],
  "Тема, отправитель, получатель, текст письма": ["Subject, sender, recipient, message text", "Assunto, remetente, destinatário, texto", "Asunto, remitente, destinatario, texto", "Betreff, Absender, Empfänger, Nachrichtentext"],
  "Найти": ["Search", "Pesquisar", "Buscar", "Suchen"],
  "Тема": ["Subject", "Assunto", "Asunto", "Betreff"],
  "От": ["From", "De", "De", "Von"],
  "Кому": ["To", "Para", "Para", "An"],
  "С даты": ["From date", "Desde", "Desde", "Von Datum"],
  "По дату": ["To date", "Até", "Hasta", "Bis Datum"],
  "Сбросить": ["Reset", "Limpar", "Restablecer", "Zurücksetzen"],
  "Папки": ["Folders", "Pastas", "Carpetas", "Ordner"],
  "Все": ["All", "Todas", "Todas", "Alle"],
  "Нет папок": ["No folders", "Sem pastas", "Sin carpetas", "Keine Ordner"],
  "Найдено:": ["Found:", "Encontrado:", "Encontrado:", "Gefunden:"],
  "Сортировка": ["Sorting", "Ordenação", "Ordenación", "Sortierung"],
  "Дата: новые сверху": ["Date: newest first", "Data: mais recentes", "Fecha: más recientes", "Datum: neueste zuerst"],
  "Дата: старые сверху": ["Date: oldest first", "Data: mais antigas", "Fecha: más antiguas", "Datum: älteste zuerst"],
  "Размер: больше сверху": ["Size: largest first", "Tamanho: maiores", "Tamaño: mayores", "Größe: größte zuerst"],
  "Размер: меньше сверху": ["Size: smallest first", "Tamanho: menores", "Tamaño: menores", "Größe: kleinste zuerst"],
  "Тема: А–Я": ["Subject: A–Z", "Assunto: A–Z", "Asunto: A–Z", "Betreff: A–Z"],
  "Тема: Я–А": ["Subject: Z–A", "Assunto: Z–A", "Asunto: Z–A", "Betreff: Z–A"],
  "Отправитель: А–Я": ["Sender: A–Z", "Remetente: A–Z", "Remitente: A–Z", "Absender: A–Z"],
  "Отправитель: Я–А": ["Sender: Z–A", "Remetente: Z–A", "Remitente: Z–A", "Absender: Z–A"],
  "Формат экспорта": ["Export format", "Formato de exportação", "Formato de exportación", "Exportformat"],
  "EML (одно письмо)": ["EML (single message)", "EML (uma mensagem)", "EML (un mensaje)", "EML (eine Nachricht)"],
  "MBOX (письма)": ["MBOX (messages)", "MBOX (mensagens)", "MBOX (mensajes)", "MBOX (Nachrichten)"],
  "VCF (контакты)": ["VCF (contacts)", "VCF (contactos)", "VCF (contactos)", "VCF (Kontakte)"],
  "ICS (календарь)": ["ICS (calendar)", "ICS (calendário)", "ICS (calendario)", "ICS (Kalender)"],
  "Файл как есть": ["Raw file", "Ficheiro original", "Archivo original", "Rohdatei"],
  "Экспорт": ["Export", "Exportar", "Exportar", "Exportieren"],
  "Тема / файл": ["Subject / file", "Assunto / ficheiro", "Asunto / archivo", "Betreff / Datei"],
  "Дата": ["Date", "Data", "Fecha", "Datum"],
  "Размер": ["Size", "Tamanho", "Tamaño", "Größe"],
  "Папка": ["Folder", "Pasta", "Carpeta", "Ordner"],
  "вложение": ["attachment", "anexo", "adjunto", "Anhang"],
  "Ничего не найдено": ["Nothing found", "Nada encontrado", "Nada encontrado", "Nichts gefunden"],
  "Загрузка…": ["Loading…", "A carregar…", "Cargando…", "Wird geladen…"],
  "Назад": ["Previous", "Anterior", "Anterior", "Zurück"],
  "Вперёд": ["Next", "Seguinte", "Siguiente", "Weiter"],
  "Объект архива": ["Archive item", "Item do arquivo", "Elemento del archivo", "Archivelement"],
  "Юридическое удержание:": ["Legal hold:", "Retenção legal:", "Retención legal:", "Legal Hold:"],
  "включено": ["enabled", "ativada", "activada", "aktiviert"],
  "Письмо содержит только HTML-тело; показывается текстовая версия недоступна. Скачайте EML, чтобы открыть его в почтовом клиенте.": ["The message only has an HTML body; the text version is unavailable. Download EML to open it in a mail client.", "A mensagem só tem corpo HTML; a versão de texto não está disponível. Transfira o EML para abrir num cliente de correio.", "El mensaje solo tiene cuerpo HTML; la versión de texto no está disponible. Descargue el EML para abrirlo en un cliente de correo.", "Die Nachricht hat nur einen HTML-Text; die Textversion ist nicht verfügbar. Laden Sie die EML herunter, um sie im Mailprogramm zu öffnen."],
  "Тело письма пустое или не распознано": ["The message body is empty or could not be parsed", "O corpo da mensagem está vazio ou não foi reconhecido", "El cuerpo del mensaje está vacío o no se pudo reconocer", "Der Nachrichtentext ist leer oder konnte nicht gelesen werden"],
  "Вложения": ["Attachments", "Anexos", "Adjuntos", "Anhänge"],
  "Скачать": ["Download", "Transferir", "Descargar", "Herunterladen"],
  "Скачать файл": ["Download file", "Transferir ficheiro", "Descargar archivo", "Datei herunterladen"],
  "Выбрать для экспорта": ["Select for export", "Selecionar para exportar", "Seleccionar para exportar", "Für Export auswählen"],
  "Резервное копирование запущено": ["Backup started", "Cópia de segurança iniciada", "Copia de seguridad iniciada", "Sicherung gestartet"],
  "Не удалось запустить бэкап": ["Could not start backup", "Não foi possível iniciar a cópia", "No se pudo iniciar la copia", "Sicherung konnte nicht gestartet werden"],
  "Остановка запрошена: текущий элемент будет дописан, архив не пострадает": ["Stop requested: the current item will finish; the archive remains consistent", "Paragem solicitada: o item atual será concluído; o arquivo permanece consistente", "Detención solicitada: el elemento actual terminará; el archivo sigue consistente", "Stopp angefordert: das aktuelle Element wird beendet; das Archiv bleibt konsistent"],
  "Не удалось остановить запуск": ["Could not stop the run", "Não foi possível parar a execução", "No se pudo detener la ejecución", "Lauf konnte nicht gestoppt werden"],
  "Остановлено": ["Cancelled", "Cancelado", "Cancelado", "Abgebrochen"],
  "Задание Windows удалено": ["Windows task deleted", "Tarefa do Windows eliminada", "Tarea de Windows eliminada", "Windows-Aufgabe gelöscht"],
  "Подготовка…": ["Preparing…", "A preparar…", "Preparando…", "Wird vorbereitet…"],
  "Добавьте первый ящик, чтобы начать резервное копирование.": ["Add your first account to start backing up.", "Adicione a primeira conta para iniciar a cópia.", "Añada la primera cuenta para empezar la copia.", "Fügen Sie das erste Konto hinzu, um mit der Sicherung zu beginnen."],
  "Пароль приложения для этого типа данных не задан, поэтому он пропускается. Откройте": ["No app password is set for this data type, so it is skipped. Open", "Não há palavra-passe de aplicação para este tipo, por isso é ignorado. Abra", "No hay contraseña de aplicación para este tipo, por eso se omite. Abra", "Für diesen Datentyp ist kein Anwendungspasswort gesetzt, daher wird er übersprungen. Öffnen Sie"],
  "«Пароли» на странице ящиков.": ["“Passwords” on the Accounts page.", "«Palavras-passe» na página Contas.", "«Contraseñas» en la página Cuentas.", "„Passwörter“ auf der Kontenseite."],
  "Не удалось загрузить запуск": ["Could not load the run", "Não foi possível carregar a execução", "No se pudo cargar la ejecución", "Lauf konnte nicht geladen werden"],
  "ошибок": ["errors", "erros", "errores", "Fehler"],
  "Объём": ["Size", "Tamanho", "Tamaño", "Größe"],
  "Почта": ["Mail", "Correio", "Correo", "E-Mail"],
  "Файлы": ["Files", "Ficheiros", "Archivos", "Dateien"],
  "Контакты": ["Contacts", "Contactos", "Contactos", "Kontakte"],
  "События": ["Events", "Eventos", "Eventos", "Termine"],
  "Шаблон": ["Template", "Modelo", "Plantilla", "Vorlage"],
  "тот же или другой ящик": ["same or another account", "a mesma ou outra conta", "la misma u otra cuenta", "dasselbe oder ein anderes Konto"],
  "Цель отличается от источника. Укажите пароли приложений для целевого сервера.": ["The target differs from the source. Enter app passwords for the target server.", "O destino é diferente da origem. Indique palavras-passe de aplicação para o servidor de destino.", "El destino es distinto del origen. Indique contraseñas de aplicación para el servidor de destino.", "Das Ziel unterscheidet sich von der Quelle. Geben Sie Anwendungspasswörter für den Zielserver ein."],
  "пароль приложения": ["app password", "palavra-passe de aplicação", "contraseña de aplicación", "Anwendungspasswort"],
  "по умолчанию — из хранилища": ["default — from the secret store", "predefinida — do cofre", "predeterminada — del almacén", "Standard — aus dem Speicher"],
  "Дополнительные серверы цели": ["Additional target servers", "Servidores de destino adicionais", "Servidores de destino adicionales", "Weitere Zielserver"],
  "Заданий восстановления пока не было": ["No restore jobs yet", "Ainda sem tarefas de restauro", "Aún no hay tareas de restauración", "Noch keine Wiederherstellungsaufträge"],
  "Правило retention сохранено": ["Retention rule saved", "Regra de retenção guardada", "Regla de retención guardada", "Aufbewahrungsregel gespeichert"],
  "Не удалось сохранить правило retention": ["Could not save retention rule", "Não foi possível guardar a regra", "No se pudo guardar la regla", "Aufbewahrungsregel konnte nicht gespeichert werden"],
  "Не удалось удалить правило retention": ["Could not delete retention rule", "Não foi possível eliminar a regra", "No se pudo eliminar la regla", "Aufbewahrungsregel konnte nicht gelöscht werden"],
  "Не удалось изменить автозапуск": ["Could not change autostart", "Não foi possível alterar o arranque automático", "No se pudo cambiar el inicio automático", "Autostart konnte nicht geändert werden"],
  "Не удалось сохранить настройки": ["Could not save settings", "Não foi possível guardar as definições", "No se pudo guardar la configuración", "Einstellungen konnten nicht gespeichert werden"],
  "Секретный ключ S3 сохранён": ["S3 secret key saved", "Chave secreta S3 guardada", "Clave secreta S3 guardada", "S3-Geheimschlüssel gespeichert"],
  "Не удалось сохранить ключ S3": ["Could not save S3 key", "Não foi possível guardar a chave S3", "No se pudo guardar la clave S3", "S3-Schlüssel konnte nicht gespeichert werden"],
  "Не удалось синхронизировать S3": ["Could not sync S3", "Não foi possível sincronizar S3", "No se pudo sincronizar S3", "S3 konnte nicht synchronisiert werden"],
  "Пароль SMTP сохранён в защищённом хранилище": ["SMTP password saved in the secret store", "Palavra-passe SMTP guardada no cofre", "Contraseña SMTP guardada en el almacén", "SMTP-Passwort im Speicher gespeichert"],
  "Не удалось сохранить пароль SMTP": ["Could not save SMTP password", "Não foi possível guardar a palavra-passe SMTP", "No se pudo guardar la contraseña SMTP", "SMTP-Passwort konnte nicht gespeichert werden"],
  "Не удалось установить системное задание": ["Could not install the system task", "Não foi possível instalar a tarefa do sistema", "No se pudo instalar la tarea del sistema", "Systemaufgabe konnte nicht installiert werden"],
  "Не удалось удалить задание": ["Could not remove the task", "Não foi possível remover a tarefa", "No se pudo eliminar la tarea", "Aufgabe konnte nicht entfernt werden"],
  "Проверка…": ["Checking…", "A verificar…", "Comprobando…", "Wird geprüft…"],
  "Обновлений нет": ["No updates", "Sem atualizações", "No hay actualizaciones", "Keine Updates"],
  "Загрузка и установка…": ["Downloading and installing…", "A transferir e instalar…", "Descargando e instalando…", "Wird heruntergeladen und installiert…"],
  "Обновление установлено. Перезапустите приложение.": ["Update installed. Restart the app.", "Atualização instalada. Reinicie a aplicação.", "Actualización instalada. Reinicie la aplicación.", "Update installiert. Starten Sie die App neu."],
  "Не удалось установить обновление": ["Could not install the update", "Não foi possível instalar a atualização", "No se pudo instalar la actualización", "Update konnte nicht installiert werden"],
  "Не удалось открыть папку логов": ["Could not open the logs folder", "Não foi possível abrir a pasta de registos", "No se pudo abrir la carpeta de registros", "Logordner konnte nicht geöffnet werden"],
  "Сам архив хранится открыто: `.eml`, `.vcf`, `.ics`, файлы и `checksums.sha256`.": ["The archive is stored openly: `.eml`, `.vcf`, `.ics`, files and `checksums.sha256`.", "O arquivo é guardado abertamente: `.eml`, `.vcf`, `.ics`, ficheiros e `checksums.sha256`.", "El archivo se guarda abiertamente: `.eml`, `.vcf`, `.ics`, archivos y `checksums.sha256`.", "Das Archiv liegt offen: `.eml`, `.vcf`, `.ics`, Dateien und `checksums.sha256`."],
  "Метаданные приложения — в": ["Application metadata is in", "Os metadados da aplicação estão em", "Los metadatos de la aplicación están en", "Anwendungsmetadaten liegen in"],
  "Можно указать локальную папку, сетевой диск или UNC/NAS-путь.": ["You can use a local folder, network drive or UNC/NAS path.", "Pode indicar uma pasta local, unidade de rede ou caminho UNC/NAS.", "Puede indicar una carpeta local, unidad de red o ruta UNC/NAS.", "Lokaler Ordner, Netzlaufwerk oder UNC/NAS-Pfad sind möglich."],
  "При смене папки существующий архив не переносится автоматически — скопируйте его вручную.": ["Changing the folder does not move the existing archive automatically — copy it manually.", "Mudar a pasta não move o arquivo existente automaticamente — copie-o manualmente.", "Cambiar la carpeta no mueve el archivo existente automáticamente; cópielo manualmente.", "Beim Ordnerwechsel wird das vorhandene Archiv nicht automatisch verschoben — kopieren Sie es manuell."],
  "Системная": ["System", "Sistema", "Sistema", "System"],
  "Светлая": ["Light", "Clara", "Clara", "Hell"],
  "Тёмная": ["Dark", "Escura", "Oscura", "Dunkel"],
  "Смена хранилища применяется при следующем запуске.": ["Changing the secret store takes effect on the next start.", "A mudança do cofre aplica-se no próximo arranque.", "El cambio del almacén se aplica al próximo inicio.", "Der Wechsel des Speichers gilt beim nächsten Start."],
  "Системное задание запускает `mailbackup-cli backup --all` и работает без открытого GUI.": ["The system task runs `mailbackup-cli backup --all` without the GUI.", "A tarefa do sistema executa `mailbackup-cli backup --all` sem a interface.", "La tarea del sistema ejecuta `mailbackup-cli backup --all` sin la interfaz.", "Die Systemaufgabe startet `mailbackup-cli backup --all` ohne GUI."],
  "Режим «без входа» требует прав администратора (Windows SYSTEM / launchd root / systemd linger).": ["The “logged out” mode requires administrator rights (Windows SYSTEM / launchd root / systemd linger).", "O modo «sem sessão» requer direitos de administrador (Windows SYSTEM / launchd root / systemd linger).", "El modo «sin sesión» requiere permisos de administrador (Windows SYSTEM / launchd root / systemd linger).", "Der Modus „ohne Anmeldung“ erfordert Administratorrechte (Windows SYSTEM / launchd root / systemd linger)."],
  "Без шифрования": ["No encryption", "Sem encriptação", "Sin cifrado", "Ohne Verschlüsselung"],
  "Сохранить пароль": ["Save password", "Guardar palavra-passe", "Guardar contraseña", "Passwort speichern"],
  "S3-хранилище (зеркало архива)": ["S3 storage (archive mirror)", "Armazenamento S3 (espelho do arquivo)", "Almacenamiento S3 (espejo del archivo)", "S3-Speicher (Archivspiegel)"],
  "Загружать архив в S3-совместимое хранилище после бэкапа": ["Upload the archive to S3-compatible storage after backup", "Carregar o arquivo para armazenamento S3 após a cópia", "Subir el archivo a almacenamiento S3 tras la copia", "Archiv nach der Sicherung in S3-kompatiblen Speicher hochladen"],
  "Регион": ["Region", "Região", "Región", "Region"],
  "Path-style запросы (MinIO/Ceph)": ["Path-style requests (MinIO/Ceph)", "Pedidos path-style (MinIO/Ceph)", "Solicitudes path-style (MinIO/Ceph)", "Path-Style-Anfragen (MinIO/Ceph)"],
  "Сохранить secret key": ["Save secret key", "Guardar chave secreta", "Guardar clave secreta", "Geheimschlüssel speichern"],
  "Синхронизировать сейчас": ["Sync now", "Sincronizar agora", "Sincronizar ahora", "Jetzt synchronisieren"],
  "Локальный архив остаётся рабочим кешем; S3 получает копию файлов. При включённом шифровании": ["The local archive remains a working cache; S3 receives a copy. With encryption enabled,", "O arquivo local continua a ser cache; o S3 recebe uma cópia. Com encriptação ativa,", "El archivo local sigue siendo caché; S3 recibe una copia. Con cifrado activo,", "Das lokale Archiv bleibt Arbeits-Cache; S3 erhält eine Kopie. Bei aktivierter Verschlüsselung"],
  "в S3 попадают уже зашифрованные файлы.": ["S3 receives already encrypted files.", "o S3 recebe ficheiros já encriptados.", "S3 recibe archivos ya cifrados.", "enthält S3 bereits verschlüsselte Dateien."],
  "никогда": ["never", "nunca", "nunca", "nie"],
  "Сжимать новые файлы архива (gzip, прозрачное чтение)": ["Compress new archive files (gzip, transparent reads)", "Comprimir novos ficheiros (gzip, leitura transparente)", "Comprimir archivos nuevos (gzip, lectura transparente)", "Neue Archivdateien komprimieren (gzip, transparentes Lesen)"],
  "Шифровать новые файлы архива (ключ в системном хранилище)": ["Encrypt new archive files (key in the system store)", "Encriptar novos ficheiros (chave no cofre do sistema)", "Cifrar archivos nuevos (clave en el almacén del sistema)", "Neue Archivdateien verschlüsseln (Schlüssel im Systemspeicher)"],
  "Шифруются только новые файлы. Ключ хранится в системном хранилище: потеря ключа означает потерю зашифрованных файлов.": ["Only new files are encrypted. The key is in the system store: losing it means losing encrypted files.", "Apenas novos ficheiros são encriptados. A chave está no cofre: perdê-la significa perder os ficheiros.", "Solo se cifran archivos nuevos. La clave está en el almacén: perderla supone perder los archivos cifrados.", "Nur neue Dateien werden verschlüsselt. Der Schlüssel liegt im Systemspeicher: Sein Verlust bedeutet Verlust der verschlüsselten Dateien."],
  "По умолчанию удалённые на сервере письма и файлы остаются в архиве навсегда.": ["By default, messages and files deleted on the server stay in the archive forever.", "Por predefinição, mensagens e ficheiros apagados no servidor ficam no arquivo para sempre.", "Por defecto, los mensajes y archivos borrados en el servidor permanecen en el archivo para siempre.", "Standardmäßig bleiben auf dem Server gelöschte Nachrichten und Dateien dauerhaft im Archiv."],
  "Правила по ящику/папке": ["Rules by account/folder", "Regras por conta/pasta", "Reglas por cuenta/carpeta", "Regeln nach Konto/Ordner"],
  "Все типы": ["All types", "Todos os tipos", "Todos los tipos", "Alle Typen"],
  "Все папки": ["All folders", "Todas as pastas", "Todas las carpetas", "Alle Ordner"],
  "Удалять через, дней": ["Delete after, days", "Eliminar após, dias", "Eliminar tras, días", "Löschen nach, Tagen"],
  "Правило включено": ["Rule enabled", "Regra ativa", "Regla activa", "Regel aktiv"],
  "Добавить правило": ["Add rule", "Adicionar regra", "Añadir regla", "Regel hinzufügen"],
  "Дней": ["Days", "Dias", "Días", "Tage"],
  "Вкл.": ["On", "Ativo", "Activo", "An"],
  "все": ["all", "todas", "todas", "alle"],
  "да": ["yes", "sim", "sí", "ja"],
  "нет": ["no", "não", "no", "nein"],
  "ОС": ["OS", "SO", "SO", "BS"],
  "Лицензия MIT. Архив открытый: письма `.eml`, контакты `.vcf`, события `.ics`, файлы «как есть».": ["MIT license. Open archive: `.eml` messages, `.vcf` contacts, `.ics` events, files as-is.", "Licença MIT. Arquivo aberto: mensagens `.eml`, contactos `.vcf`, eventos `.ics`, ficheiros originais.", "Licencia MIT. Archivo abierto: mensajes `.eml`, contactos `.vcf`, eventos `.ics`, archivos originales.", "MIT-Lizenz. Offenes Archiv: `.eml`-Nachrichten, `.vcf`-Kontakte, `.ics`-Termine, Dateien unverändert."],
  "Проверить обновления": ["Check for updates", "Verificar atualizações", "Buscar actualizaciones", "Nach Updates suchen"],
  "Открыть логи": ["Open logs", "Abrir registos", "Abrir registros", "Logs öffnen"],
  "Установить": ["Install", "Instalar", "Instalar", "Installieren"],
  "Выберите ящики для проверки": ["Select accounts to verify", "Selecione contas para verificar", "Seleccione cuentas para verificar", "Wählen Sie Konten zur Prüfung"],
  "Проверка запущена": ["Verification started", "Verificação iniciada", "Verificación iniciada", "Prüfung gestartet"],
  "Не удалось загрузить отчёт": ["Could not load the report", "Não foi possível carregar o relatório", "No se pudo cargar el informe", "Bericht konnte nicht geladen werden"],
  "Помечено для повторной загрузки:": ["Marked for re-download:", "Marcado para nova transferência:", "Marcado para volver a descargar:", "Zum erneuten Herunterladen markiert:"],
  "Не удалось пометить элементы": ["Could not mark items", "Não foi possível marcar itens", "No se pudieron marcar elementos", "Elemente konnten nicht markiert werden"],
  "Ящики": ["Accounts", "Contas", "Cuentas", "Konten"],
  "Запустите проверку, чтобы увидеть отчёт.": ["Run a verification to see the report.", "Execute uma verificação para ver o relatório.", "Ejecute una verificación para ver el informe.", "Starten Sie eine Prüfung, um den Bericht zu sehen."],
  "Файл": ["File", "Ficheiro", "Archivo", "Datei"],
  "История проверок": ["Verification history", "Histórico de verificações", "Historial de verificaciones", "Prüfungsverlauf"],
  "Проверок пока не было": ["No verifications yet", "Ainda sem verificações", "Aún no hay verificaciones", "Noch keine Prüfungen"],
  "завершена": ["finished", "concluída", "finalizada", "abgeschlossen"],
  "выполняется": ["running", "em curso", "en curso", "läuft"],
  "Укажите корректный адрес электронной почты": ["Enter a valid email address", "Indique um e-mail válido", "Introduzca un correo válido", "Geben Sie eine gültige E-Mail-Adresse ein"],
  "Ящик обновлён": ["Account updated", "Conta atualizada", "Cuenta actualizada", "Konto aktualisiert"],
  "Ящик добавлен": ["Account added", "Conta adicionada", "Cuenta añadida", "Konto hinzugefügt"],
  "Редактирование ящика": ["Edit account", "Editar conta", "Editar cuenta", "Konto bearbeiten"],
  "Новый ящик": ["New account", "Nova conta", "Nueva cuenta", "Neues Konto"],
  "Адрес электронной почты": ["Email address", "Endereço de e-mail", "Dirección de correo", "E-Mail-Adresse"],
  "Адрес нельзя изменить. Для смены адреса создайте новый ящик.": ["The address cannot be changed. Create a new account to use another address.", "O endereço não pode ser alterado. Crie uma nova conta para outro endereço.", "La dirección no se puede cambiar. Cree otra cuenta para otra dirección.", "Die Adresse kann nicht geändert werden. Erstellen Sie für eine andere Adresse ein neues Konto."],
  "Отображаемое имя": ["Display name", "Nome apresentado", "Nombre mostrado", "Anzeigename"],
  "Личный ящик": ["Personal account", "Conta pessoal", "Cuenta personal", "Persönliches Konto"],
  "Провайдер / сервис": ["Provider / service", "Fornecedor / serviço", "Proveedor / servicio", "Anbieter / Dienst"],
  "Другой IMAP/DAV": ["Other IMAP/DAV", "Outro IMAP/DAV", "Otro IMAP/DAV", "Anderes IMAP/DAV"],
  "Россия": ["Russia", "Rússia", "Rusia", "Russland"],
  "Включён": ["Enabled", "Ativado", "Activado", "Aktiviert"],
  "Почта (IMAP)": ["Mail (IMAP)", "Correio (IMAP)", "Correo (IMAP)", "E-Mail (IMAP)"],
  "Сервер": ["Server", "Servidor", "Servidor", "Server"],
  "Порт": ["Port", "Porta", "Puerto", "Port"],
  "Шифрование": ["Encryption", "Encriptação", "Cifrado", "Verschlüsselung"],
  "Без шифрования (не рекомендуется)": ["No encryption (not recommended)", "Sem encriptação (não recomendado)", "Sin cifrado (no recomendado)", "Ohne Verschlüsselung (nicht empfohlen)"],
  "Логин (если не совпадает с адресом)": ["Username (if different from the address)", "Utilizador (se diferente do endereço)", "Usuario (si difiere de la dirección)", "Benutzername (falls abweichend)"],
  "Файлы (WebDAV/OAuth)": ["Files (WebDAV/OAuth)", "Ficheiros (WebDAV/OAuth)", "Archivos (WebDAV/OAuth)", "Dateien (WebDAV/OAuth)"],
  "Режим": ["Mode", "Modo", "Modo", "Modus"],
  "Яндекс.Диск REST (OAuth)": ["Yandex Disk REST (OAuth)", "Yandex Disk REST (OAuth)", "Yandex Disk REST (OAuth)", "Yandex Disk REST (OAuth)"],
  "Логин WebDAV": ["WebDAV username", "Utilizador WebDAV", "Usuario WebDAV", "WebDAV-Benutzername"],
  "по умолчанию — адрес почты": ["default — email address", "predefinição — endereço de e-mail", "predeterminado — correo", "Standard — E-Mail-Adresse"],
  "Контакты и календарь": ["Contacts and calendar", "Contactos e calendário", "Contactos y calendario", "Kontakte und Kalender"],
  "Для контактов Mail.ru создайте отдельный пароль приложения с типом CardDAV (нужен привязанный телефон) и укажите его в поле «Пароль контактов». Адрес сервера: https://carddav.mail.ru/.": ["For Mail.ru contacts, create a separate app password of type CardDAV (a linked phone is required) and enter it under “Contacts password”. Server: https://carddav.mail.ru/.", "Para contactos Mail.ru, crie uma palavra-passe de aplicação do tipo CardDAV (é necessário um telefone associado) e indique-a em «Palavra-passe dos contactos». Servidor: https://carddav.mail.ru/.", "Para contactos de Mail.ru, cree una contraseña de aplicación de tipo CardDAV (se requiere un teléfono vinculado) e indíquela en «Contraseña de contactos». Servidor: https://carddav.mail.ru/.", "Für Mail.ru-Kontakte ein separates Anwendungspasswort vom Typ CardDAV erstellen (verknüpftes Telefon erforderlich) und unter „Kontakte-Passwort“ eintragen. Server: https://carddav.mail.ru/."],
  "Для Яндекса и Mail.ru нужны пароли приложений, а не основной пароль. Включите IMAP в настройках ящика. Пустое поле означает, что этот тип данных не будет копироваться.": ["Yandex and Mail.ru require app passwords, not the main password. Enable IMAP in the account settings. An empty field means this data type will not be backed up.", "Yandex e Mail.ru exigem palavras-passe de aplicação, não a principal. Ative o IMAP nas definições da conta. Um campo vazio significa que este tipo não será copiado.", "Yandex y Mail.ru requieren contraseñas de aplicación, no la principal. Active IMAP en los ajustes de la cuenta. Un campo vacío significa que este tipo no se copiará.", "Yandex und Mail.ru benötigen Anwendungspasswörter, nicht das Hauptpasswort. Aktivieren Sie IMAP in den Kontoeinstellungen. Ein leeres Feld bedeutet, dass dieser Datentyp nicht gesichert wird."],
  "Пароль почты": ["Mail password", "Palavra-passe do correio", "Contraseña del correo", "E-Mail-Passwort"],
  "Пароль файлов": ["Files password", "Palavra-passe dos ficheiros", "Contraseña de archivos", "Dateien-Passwort"],
  "Пароль контактов": ["Contacts password", "Palavra-passe dos contactos", "Contraseña de contactos", "Kontakte-Passwort"],
  "Пароль календаря": ["Calendar password", "Palavra-passe do calendário", "Contraseña del calendario", "Kalender-Passwort"],
  "Отмена": ["Cancel", "Cancelar", "Cancelar", "Abbrechen"],
  "Сохранение…": ["Saving…", "A guardar…", "Guardando…", "Wird gespeichert…"],
  "Сохранить": ["Save", "Guardar", "Guardar", "Speichern"],
  "Выберите ящики": ["Select accounts", "Selecione contas", "Seleccione cuentas", "Konten auswählen"],
  "Выберите ящик": ["Select an account", "Selecione uma conta", "Seleccione una cuenta", "Konto auswählen"],
  "Все ящики": ["All accounts", "Todas as contas", "Todas las cuentas", "Alle Konten"],
  "Поиск по email, имени или провайдеру…": ["Search by email, name or provider…", "Pesquisar por e-mail, nome ou fornecedor…", "Buscar por correo, nombre o proveedor…", "Nach E-Mail, Name oder Anbieter suchen…"],
  "Показаны первые 300 — уточните запрос": ["Showing the first 300 — refine your search", "A mostrar os primeiros 300 — refine a pesquisa", "Mostrando los primeros 300: refine la búsqueda", "Die ersten 300 werden angezeigt — Suche verfeinern"],
  "Закрыть": ["Close", "Fechar", "Cerrar", "Schließen"],
  "ОК": ["OK", "OK", "OK", "OK"],
  "Ошибка": ["Error", "Erro", "Error", "Fehler"],
  "Выполняется": ["Running", "Em curso", "En curso", "Läuft"],
  "Ещё не копировался": ["Never backed up", "Ainda sem cópia", "Aún sin copia", "Noch nie gesichert"],
  "Не настроено": ["Not configured", "Não configurado", "No configurado", "Nicht konfiguriert"],
  "Этот интерфейс открыт в обычном браузере. Запустите `npm run tauri dev` или собранное приложение MailBackup-Rust.": ["This interface is open in a regular browser. Run `npm run tauri dev` or the built MailBackup-Rust app.", "Esta interface está aberta num navegador normal. Execute `npm run tauri dev` ou a aplicação MailBackup-Rust.", "Esta interfaz está abierta en un navegador normal. Ejecute `npm run tauri dev` o la aplicación MailBackup-Rust.", "Diese Oberfläche ist in einem normalen Browser geöffnet. Starten Sie `npm run tauri dev` oder die MailBackup-Rust-App."],
  "Не удалось открыть папку архива": ["Could not open the archive folder", "Não foi possível abrir a pasta do arquivo", "No se pudo abrir la carpeta del archivo", "Archivordner konnte nicht geöffnet werden"],
  "Папка архива": ["Archive folder", "Pasta do arquivo", "Carpeta del archivo", "Archivordner"]
};

function pick(value: Translation, lang: Lang): string {
  if (lang === "en") return value[0];
  if (lang === "pt") return value[1];
  if (lang === "es") return value[2];
  if (lang === "de") return value[3];
  return value[0];
}

export function translateLegacy(text: string, lang: Lang): string {
  if (lang === "ru") return text;
  const key = text.trim().replace(/\s+/g, " ");
  if (!key) return text;
  const patterns: Array<[RegExp, readonly [string, string, string, string]]> = [
    [/^Файл сохранён:\s*(.+)$/, ["File saved: $1", "Ficheiro guardado: $1", "Archivo guardado: $1", "Datei gespeichert: $1"]],
    [/^Сохранено паролей:\s*(\d+)$/, ["Passwords saved: $1", "Palavras-passe guardadas: $1", "Contraseñas guardadas: $1", "Passwörter gespeichert: $1"]],
    [/^Импорт: создано (\d+), обновлено (\d+)$/, ["Import: $1 created, $2 updated", "Importação: $1 criadas, $2 atualizadas", "Importación: $1 creadas, $2 actualizadas", "Import: $1 erstellt, $2 aktualisiert"]],
    [/^Экспорт \((\d+)\)$/, ["Export ($1)", "Exportar ($1)", "Exportar ($1)", "Exportieren ($1)"]],
    [/^Выбрано ящиков:\s*(\d+)$/, ["Accounts selected: $1", "Contas selecionadas: $1", "Cuentas seleccionadas: $1", "Konten ausgewählt: $1"]],
    [/^Показаны первые (\d+) — уточните запрос$/, ["Showing the first $1 — refine your search", "A mostrar os primeiros $1 — refine a pesquisa", "Mostrando los primeros $1: refine la búsqueda", "Die ersten $1 werden angezeigt — Suche verfeinern"]],
    [/^Файл сохранён:\s*(.+)$/, ["File saved: $1", "Ficheiro guardado: $1", "Archivo guardado: $1", "Datei gespeichert: $1"]],
    [/^Запущено заданий:\s*(\d+)$/, ["Jobs started: $1", "Tarefas iniciadas: $1", "Tareas iniciadas: $1", "Aufträge gestartet: $1"]],
    [/^Проиндексировано объектов:\s*(\d+)$/, ["Items reindexed: $1", "Itens reindexados: $1", "Elementos reindexados: $1", "Elemente neu indexiert: $1"]],
    [/^Помечено для повторной загрузки:\s*(\d+)$/, ["Marked for re-download: $1", "Marcados para nova transferência: $1", "Marcados para volver a descargar: $1", "Zum erneuten Herunterladen markiert: $1"]],
    [/^Бэкап\s+(.+)\s+запущен$/, ["Backup started for $1", "Cópia iniciada para $1", "Copia iniciada para $1", "Sicherung für $1 gestartet"]],
    [/^Резервное копирование завершено$/, ["Backup completed", "Cópia de segurança concluída", "Copia de seguridad completada", "Sicherung abgeschlossen"]],
    [/^Резервное копирование завершено частично$/, ["Backup completed partially", "Cópia concluída parcialmente", "Copia completada parcialmente", "Sicherung teilweise abgeschlossen"]],
    [/^УСПЕХ\. Запланированная задача "(.+)" была успешно создана\.?/, ["SUCCESS. Scheduled task \"$1\" was created successfully.", "SUCESSO. A tarefa agendada \"$1\" foi criada.", "CORRECTO. La tarea programada \"$1\" se creó correctamente.", "ERFOLG. Die geplante Aufgabe \"$1\" wurde erstellt."]],
    [/^(.+?): Почта: Ошибка протокола IMAP: Сервер отклонил логин или пароль: (.+?)\. Проверьте адрес сервера, порт, тип шифрования и пароль приложения\.$/, ["$1: Mail: IMAP protocol error: server rejected login or password: $2. Check the server address, port, encryption type and app password.", "$1: Correio: erro do protocolo IMAP: o servidor rejeitou o login ou a palavra-passe: $2. Verifique o endereço, a porta, a encriptação e a palavra-passe de aplicação.", "$1: Correo: error del protocolo IMAP: el servidor rechazó el usuario o la contraseña: $2. Compruebe el servidor, el puerto, el cifrado y la contraseña de aplicación.", "$1: E-Mail: IMAP-Protokollfehler: Server hat Anmeldung oder Passwort abgelehnt: $2. Prüfen Sie Server, Port, Verschlüsselung und Anwendungspasswort."]],
    [/^Почта: Ошибка протокола IMAP: Сервер отклонил логин или пароль: (.+?)\. Проверьте адрес сервера, порт, тип шифрования и пароль приложения\.$/, ["Mail: IMAP protocol error: server rejected login or password: $1. Check the server address, port, encryption type and app password.", "Correio: erro do protocolo IMAP: o servidor rejeitou o login ou a palavra-passe: $1. Verifique o endereço, a porta, a encriptação e a palavra-passe de aplicação.", "Correo: error del protocolo IMAP: el servidor rechazó el usuario o la contraseña: $1. Compruebe el servidor, el puerto, el cifrado y la contraseña de aplicación.", "E-Mail: IMAP-Protokollfehler: Server hat Anmeldung oder Passwort abgelehnt: $1. Prüfen Sie Server, Port, Verschlüsselung und Anwendungspasswort."]],
    [/^(.+?): Почта: Ошибка протокола IMAP: (.+)$/, ["$1: Mail: IMAP protocol error: $2", "$1: Correio: erro do protocolo IMAP: $2", "$1: Correo: error del protocolo IMAP: $2", "$1: E-Mail: IMAP-Protokollfehler: $2"]],
    [/^Почта: Ошибка протокола IMAP: (.+)$/, ["Mail: IMAP protocol error: $1", "Correio: erro do protocolo IMAP: $1", "Correo: error del protocolo IMAP: $1", "E-Mail: IMAP-Protokollfehler: $1"]],
    [/^(.*): Контакты: Ошибка протокола DAV: На сервере (https?:\/\/\S+) не найдено адресных книг\. Создайте отдельный пароль приложения с типом CardDAV \(телефон должен быть привязан\) и укажите его в поле «Пароль контактов»\.$/, ["$1: Contacts: DAV protocol error: no address books found on $2. Create a separate CardDAV app password (a linked phone is required) and enter it under “Contacts password”.", "$1: Contactos: erro DAV: não foram encontradas agendas em $2. Crie uma palavra-passe de aplicação CardDAV (é necessário um telefone associado) e indique-a em «Palavra-passe dos contactos».", "$1: Contactos: error DAV: no se encontraron libretas en $2. Cree una contraseña de aplicación CardDAV (se requiere un teléfono vinculado) e indíquela en «Contraseña de contactos».", "$1: Kontakte: DAV-Fehler: Auf $2 wurden keine Adressbücher gefunden. Erstellen Sie ein separates CardDAV-Anwendungspasswort (verknüpftes Telefon erforderlich) und tragen Sie es unter „Kontakte-Passwort“ ein."]],
    [/^Пароли хранятся в (.+) и никогда не пишутся в SQLite, архив или логи\.$/, ["Passwords are stored in $1 and are never written to SQLite, the archive or logs.", "As palavras-passe são guardadas em $1 e nunca são escritas em SQLite, no arquivo ou nos registos.", "Las contraseñas se guardan en $1 y nunca se escriben en SQLite, el archivo ni los registros.", "Passwörter werden in $1 gespeichert und nie in SQLite, Archiv oder Logs geschrieben."]]
  ];
  for (const [regex, values] of patterns) {
    if (regex.test(key)) return key.replace(regex, pick(values, lang));
  }
  const value = PHRASES[key];
  if (!value) return text;
  return pick(value, lang);
}

export function installLegacyTranslator(getLang: () => Lang): () => void {
  if (typeof document === "undefined") return () => {};
  const textOriginals = new WeakMap<Text, string>();
  const textRendered = new WeakMap<Text, string>();
  const attrOriginals = new WeakMap<Element, Map<string, string>>();
  const attrRendered = new WeakMap<Element, Map<string, string>>();
  let observer: MutationObserver | null = null;
  let scheduled = false;

  const translateText = (node: Text) => {
    const current = node.nodeValue ?? "";
    let original = textOriginals.get(node);
    if (original !== undefined) {
      const rendered = textRendered.get(node);
      // Svelte can reuse a text node and update it (Running → OK). The old
      // cached source must not be restored over the new value.
      if (current !== original && current !== rendered) {
        textOriginals.delete(node);
        textRendered.delete(node);
        original = undefined;
      }
    }
    if (original === undefined) {
      original = current;
      if (translateLegacy(original, "en") === original) return;
      textOriginals.set(node, original);
    }
    const lang = getLang();
    const next = lang === "ru" ? original : translateLegacy(original, lang);
    if (node.nodeValue !== next) node.nodeValue = next;
    textRendered.set(node, next);
  };

  const translateElement = (element: Element) => {
    for (const attr of ["placeholder", "title", "aria-label", "alt"]) {
      const current = element.getAttribute(attr);
      if (!current) continue;
      let originals = attrOriginals.get(element);
      if (!originals) {
        originals = new Map();
        attrOriginals.set(element, originals);
      }
      let rendered = attrRendered.get(element);
      if (!rendered) {
        rendered = new Map();
        attrRendered.set(element, rendered);
      }
      let original = originals.get(attr);
      if (
        original !== undefined &&
        current !== original &&
        current !== rendered.get(attr)
      ) {
        originals.delete(attr);
        rendered.delete(attr);
        original = undefined;
      }
      if (original === undefined) {
        if (translateLegacy(current, "en") === current) continue;
        original = current;
        originals.set(attr, original);
      }
      const lang = getLang();
      const next = lang === "ru" ? original : translateLegacy(original, lang);
      if (current !== next) element.setAttribute(attr, next);
      rendered.set(attr, next);
    }
  };

  const walk = (root: Node) => {
    if (root.nodeType === Node.TEXT_NODE) {
      translateText(root as Text);
      return;
    }
    if (!(root instanceof Element)) return;
    translateElement(root);
    const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT);
    let node = walker.nextNode();
    while (node) {
      if (node.nodeType === Node.TEXT_NODE) translateText(node as Text);
      else translateElement(node as Element);
      node = walker.nextNode();
    }
  };

  const run = () => {
    scheduled = false;
    observer?.disconnect();
    walk(document.body);
    observer?.observe(document.body, {
      subtree: true,
      childList: true,
      characterData: true,
      attributes: true,
      attributeFilter: ["placeholder", "title", "aria-label", "alt"]
    });
  };

  const schedule = () => {
    if (scheduled) return;
    scheduled = true;
    queueMicrotask(run);
  };

  observer = new MutationObserver((mutations) => {
    for (const mutation of mutations) {
      if (mutation.type === "childList") {
        for (const node of mutation.addedNodes) walk(node);
      } else if (mutation.type === "characterData") {
        translateText(mutation.target as Text);
      } else if (mutation.type === "attributes") {
        translateElement(mutation.target as Element);
      }
    }
  });
  observer.observe(document.body, {
    subtree: true,
    childList: true,
    characterData: true,
    attributes: true,
    attributeFilter: ["placeholder", "title", "aria-label", "alt"]
  });

  const unsubscribe = localeStore.subscribe(() => schedule());
  run();
  return () => {
    unsubscribe();
    observer?.disconnect();
  };
}

// Imported lazily to avoid a circular import at module evaluation time.
import { locale as localeStore } from "./i18n";
