//! The launcher's texts in the game's six languages: the code names every text by its English wording, as the port menu
//! does (render/src/i18n.rs); a missing one stays English, and the tests keep the columns complete. {0}, {1} = values.
//! Error details (names, paths, messages of the build tools) stay English.
use std::sync::atomic::{AtomicU8, Ordering};

static LANG: AtomicU8 = AtomicU8::new(0);

/// 0 en, 1 fr, 2 de, 3 es, 4 it, 5 nl (the game's order, installrec::LANG_NAMES)
pub fn set(l: u8) { LANG.store(if l as usize <= COLS { l } else { 0 }, Ordering::Relaxed); }
pub fn lang() -> u8 { LANG.load(Ordering::Relaxed) }

/// the first of the computer's languages that the launcher has
pub fn system() -> u8 {
    use sdl3_sys::everything::*;
    let mut n = 0;
    unsafe {
        let l = SDL_GetPreferredLocales(&mut n);
        if l.is_null() { return 0; }
        let r = (0..n as usize).map(|i| *l.add(i)).filter(|p| !p.is_null() && !(**p).language.is_null())
            .find_map(|p| code(&std::ffi::CStr::from_ptr((*p).language).to_string_lossy()));
        SDL_free(l as _);
        r.unwrap_or(0)
    }
}
fn code(l: &str) -> Option<u8> { ["en", "fr", "de", "es", "it", "nl"].iter().position(|c| l.eq_ignore_ascii_case(c)).map(|i| i as u8) }

pub fn tr(en: &'static str) -> &'static str { tr_in(lang(), en) }
fn tr_in(l: u8, en: &'static str) -> &'static str {
    if l == 0 || l as usize > COLS { return en; }
    TABLE.iter().find(|(k, _)| *k == en).map_or(en, |(_, t)| t[l as usize - 1])
}

/// a text with its values put in
pub fn trf(en: &'static str, v: &[&dyn std::fmt::Display]) -> String { fill(tr(en), v) }
fn fill(s: &str, v: &[&dyn std::fmt::Display]) -> String {
    let mut out = String::new();
    let mut rest = s;
    // one pass: a value that itself contains braces is not looked at again
    while let Some(i) = rest.find('{') {
        out.push_str(&rest[..i]);
        let n = rest[i + 1..].chars().next().and_then(|c| c.to_digit(10)).filter(|_| rest[i + 2..].starts_with('}')).and_then(|n| v.get(n as usize));
        match n { Some(x) => { out.push_str(&x.to_string()); rest = &rest[i + 3..]; } None => { out.push('{'); rest = &rest[i + 1..]; } }
    }
    out + rest
}

const COLS: usize = 5;
/// (English, [fr, de, es, it, nl])
const TABLE: &[(&str, [&str; COLS])] = &[
    // words (buttons)
    ("Disc image…", ["Image disque…", "Disc-Image…", "Imagen de disco…", "Immagine disco…", "Schijfimage…"]),
    ("Disc folder…", ["Dossier du disque…", "Disc-Ordner…", "Carpeta del disco…", "Cartella del disco…", "Schijfmap…"]),
    ("Own tools…", ["Outils…", "Eigene Tools…", "Herramientas…", "Strumenti…", "Eigen tools…"]),
    ("Original (1999)", ["Original (1999)", "Original (1999)", "Original (1999)", "Originale (1999)", "Origineel (1999)"]),
    ("Modern", ["Moderne", "Modern", "Moderno", "Moderno", "Modern"]),
    ("Language", ["Langue", "Sprache", "Idioma", "Lingua", "Taal"]),
    ("Quit", ["Quitter", "Beenden", "Salir", "Esci", "Stoppen"]),
    ("Download", ["Télécharger", "Herunterladen", "Descargar", "Scarica", "Downloaden"]),
    ("Choose file…", ["Choisir un fichier…", "Datei wählen…", "Elegir archivo…", "Scegli file…", "Bestand kiezen…"]),
    ("Skip", ["Passer", "Überspringen", "Omitir", "Salta", "Overslaan"]),
    ("Cancel", ["Annuler", "Abbrechen", "Cancelar", "Annulla", "Annuleren"]),
    ("Play", ["Jouer", "Spielen", "Jugar", "Gioca", "Spelen"]),
    ("Discs…", ["Disques…", "Discs…", "Discos…", "Dischi…", "Schijven…"]),
    ("Add disc image…", ["Ajouter une image…", "Image hinzufügen…", "Añadir imagen…", "Aggiungi immagine…", "Image toevoegen…"]),
    ("Add disc folder…", ["Ajouter un dossier…", "Ordner hinzufügen…", "Añadir carpeta…", "Aggiungi cartella…", "Map toevoegen…"]),
    ("Play as EU 1.0", ["Jouer en EU 1.0", "Als EU 1.0 spielen", "Jugar como EU 1.0", "Gioca come EU 1.0", "Speel als EU 1.0"]),
    ("Play as US 1.6", ["Jouer en US 1.6", "Als US 1.6 spielen", "Jugar como US 1.6", "Gioca come US 1.6", "Speel als US 1.6"]),
    ("Remove EU 1.0", ["Retirer EU 1.0", "EU 1.0 entfernen", "Quitar EU 1.0", "Rimuovi EU 1.0", "Verwijder EU 1.0"]),
    ("Remove US 1.6", ["Retirer US 1.6", "US 1.6 entfernen", "Quitar US 1.6", "Rimuovi US 1.6", "Verwijder US 1.6"]),
    ("Back", ["Retour", "Zurück", "Volver", "Indietro", "Terug"]),
    ("Retry", ["Réessayer", "Nochmal", "Reintentar", "Riprova", "Opnieuw"]),
    ("Open folder", ["Ouvrir le dossier", "Ordner öffnen", "Abrir carpeta", "Apri cartella", "Map openen"]),
    ("Test", ["Tester", "Testen", "Probar", "Prova", "Testen"]),
    ("Done", ["Terminé", "Fertig", "Listo", "Fatto", "Klaar"]),
    ("On", ["Oui", "An", "Sí", "Sì", "Aan"]),
    ("Off", ["Non", "Aus", "No", "No", "Uit"]),
    ("Folder…", ["Dossier…", "Ordner…", "Carpeta…", "Cartella…", "Map…"]),
    ("Not now", ["Pas maintenant", "Nicht jetzt", "Ahora no", "Non ora", "Niet nu"]),
    ("Continue", ["Continuer", "Weiter", "Continuar", "Continua", "Doorgaan"]),
    ("Continue upscaling", ["Continuer l'agrandissement", "Hochskalieren fortsetzen", "Continuar el escalado", "Continua l'upscaling", "Doorgaan met opschalen"]),
    ("Keep", ["Garder", "Behalten", "Conservar", "Mantieni", "Behouden"]),
    ("Upscale again", ["Agrandir à nouveau", "Neu hochskalieren", "Escalar de nuevo", "Ripeti l'upscaling", "Opnieuw opschalen"]),
    ("Original", ["Originales", "Original", "Originales", "Originali", "Origineel"]),
    ("Upscale", ["Agrandir", "Hochskalieren", "Escalar", "Upscaling", "Opschalen"]),
    ("Select", ["Choisir", "Wählen", "Elegir", "Scegli", "Kiezen"]),
    // headings
    ("Welcome to {0}", ["Bienvenue dans {0}", "Willkommen bei {0}", "Te damos la bienvenida a {0}", "Ti diamo il benvenuto in {0}", "Welkom bij {0}"]),
    ("Copying the game files", ["Copie des fichiers du jeu", "Spieldateien werden kopiert", "Copiando los archivos del juego", "Copia dei file del gioco", "Spelbestanden kopiëren"]),
    ("Building the game", ["Construction du jeu", "Das Spiel wird gebaut", "Construyendo el juego", "Creazione del gioco", "Het spel wordt gebouwd"]),
    ("Sharper textures", ["Textures plus nettes", "Schärfere Texturen", "Texturas más nítidas", "Texture più nitide", "Scherpere textures"]),
    ("Upscaling model", ["Modèle d'agrandissement", "Hochskalier-Modell", "Modelo de escalado", "Modello di upscaling", "Opschaalmodel"]),
    ("Downloading the model", ["Téléchargement du modèle", "Modell wird heruntergeladen", "Descargando el modelo", "Download del modello", "Model downloaden"]),
    ("Upscaling textures", ["Agrandissement des textures", "Texturen werden hochskaliert", "Escalando las texturas", "Upscaling delle texture", "Textures opschalen"]),
    (crate::look::QUESTION, ["Comment voulez-vous jouer ?", "Wie möchtest du spielen?", "¿Cómo quieres jugar?", "Come vuoi giocare?", "Hoe wil je spelen?"]),
    (crate::look::MODERN, ["Écran large, net et fluide sur les écrans d'aujourd'hui, nouveaux menus et beaucoup de bugs du jeu corrigés.", "Breitbild, scharf und flüssig auf heutigen Bildschirmen, neue Menüs und viele behobene Fehler des Spiels.", "Panorámico, nítido y fluido en las pantallas de hoy, con menús nuevos y muchos fallos del juego corregidos.", "Panoramico, nitido e fluido sugli schermi di oggi, nuovi menu e molti bug del gioco corretti.", "Breedbeeld, scherp en vloeiend op de schermen van nu, nieuwe menu's en veel verholpen fouten van het spel."]),
    (crate::look::ORIGINAL, ["Le jeu tel qu'il était sur le disque en 1999, avec son image, ses menus et ses bugs.", "Das Spiel, wie es 1999 auf der Disc war, mit seinem Bild, seinen Menüs und seinen Fehlern.", "El juego tal como venía en el disco en 1999, con su imagen, sus menús y sus fallos.", "Il gioco com'era sul disco nel 1999, con la sua immagine, i suoi menu e i suoi bug.", "Het spel zoals het in 1999 op de schijf stond, met zijn beeld, menu's en fouten."]),
    (crate::look::LATER, ["À changer plus tard dans les réglages, ligne Preset.", "Das lässt sich später in den Einstellungen ändern, erste Zeile: Preset.", "Puedes cambiarlo después en los ajustes, primera línea: Preset.", "Puoi cambiarlo più tardi nelle impostazioni, prima riga: Preset.", "Je kunt dit later wijzigen in de instellingen, eerste regel: Preset."]),
    ("Ready to play", ["Prêt à jouer", "Bereit zum Spielen", "Todo listo para jugar", "Pronto per giocare", "Klaar om te spelen"]),
    ("Game discs", ["Disques du jeu", "Spiel-Discs", "Discos del juego", "Dischi del gioco", "Spelschijven"]),
    ("Something went wrong", ["Un problème est survenu", "Etwas ist schiefgelaufen", "Algo ha salido mal", "Qualcosa è andato storto", "Er ging iets mis"]),
    ("Own tools", ["Vos propres outils", "Eigene Tools", "Herramientas propias", "Strumenti propri", "Eigen tools"]),
    // texts
    ("Choose your {0} PC CD: its disc image (.iso, .bin or .cue) or the folder of the inserted disc. You can also drop it on this window. The files are copied once; nothing is sent anywhere.", [
        "Choisissez votre CD PC de {0} : son image disque (.iso, .bin ou .cue) ou le dossier du disque inséré. Vous pouvez aussi le déposer sur cette fenêtre. Les fichiers sont copiés une seule fois ; rien n'est envoyé.",
        "Wähle deine PC-CD von {0}: ihr Disc-Image (.iso, .bin oder .cue) oder den Ordner der eingelegten Disc. Du kannst sie auch auf dieses Fenster ziehen. Die Dateien werden einmal kopiert; nichts wird irgendwohin gesendet.",
        "Elige tu CD de PC de {0}: su imagen de disco (.iso, .bin o .cue) o la carpeta del disco insertado. También puedes soltarla en esta ventana. Los archivos se copian una sola vez; no se envía nada.",
        "Scegli il tuo CD PC di {0}: la sua immagine disco (.iso, .bin o .cue) o la cartella del disco inserito. Puoi anche trascinarla su questa finestra. I file vengono copiati una sola volta; non viene inviato nulla.",
        "Kies je pc-cd van {0}: de schijfimage (.iso, .bin of .cue) of de map van de geplaatste schijf. Je kunt hem ook op dit venster slepen. De bestanden worden één keer gekopieerd; er wordt niets verstuurd."]),
    ("Once only: 10 to 30 minutes, with tools from their official sites.", [
        "Une seule fois : 10 à 30 minutes, avec des outils de leurs sites officiels.",
        "Nur einmal: 10 bis 30 Minuten, mit Tools von ihren offiziellen Seiten.",
        "Solo una vez: de 10 a 30 minutos, con herramientas de sus sitios oficiales.",
        "Una volta sola: da 10 a 30 minuti, con strumenti dai siti ufficiali.",
        "Eén keer: 10 tot 30 minuten, met tools van hun officiële sites."]),
    ("An earlier upscaling run stopped part-way. Measuring this computer's graphics card…", [
        "Un agrandissement précédent s'est arrêté en cours de route. Mesure de la carte graphique de cet ordinateur…",
        "Ein früheres Hochskalieren wurde unterbrochen. Die Grafikkarte dieses Computers wird gemessen…",
        "Un escalado anterior se detuvo a medias. Midiendo la tarjeta gráfica de este ordenador…",
        "Un upscaling precedente si è fermato a metà. Misurazione della scheda grafica di questo computer…",
        "Een eerdere opschaling is halverwege gestopt. De grafische kaart van deze computer wordt gemeten…"]),
    ("Upscaling cannot continue on this computer ({0}). The textures done so far stay in use.", [
        "L'agrandissement ne peut pas continuer sur cet ordinateur ({0}). Les textures déjà faites restent utilisées.",
        "Das Hochskalieren kann auf diesem Computer nicht weitergehen ({0}). Die fertigen Texturen werden weiter benutzt.",
        "El escalado no puede continuar en este ordenador ({0}). Las texturas ya hechas se siguen usando.",
        "L'upscaling non può continuare su questo computer ({0}). Le texture già pronte restano in uso.",
        "Opschalen kan op deze computer niet doorgaan ({0}). De textures die klaar zijn, blijven in gebruik."]),
    ("An earlier upscaling run stopped part-way ({0} textures done). The rest takes {1} on this computer. The game uses every finished texture already.", [
        "Un agrandissement précédent s'est arrêté en cours de route ({0} textures faites). Le reste prend {1} sur cet ordinateur. Le jeu utilise déjà chaque texture terminée.",
        "Ein früheres Hochskalieren wurde unterbrochen ({0} Texturen fertig). Der Rest dauert {1} auf diesem Computer. Das Spiel benutzt jede fertige Textur schon jetzt.",
        "Un escalado anterior se detuvo a medias ({0} texturas hechas). El resto tarda {1} en este ordenador. El juego ya usa todas las texturas terminadas.",
        "Un upscaling precedente si è fermato a metà ({0} texture pronte). Il resto richiede {1} su questo computer. Il gioco usa già ogni texture pronta.",
        "Een eerdere opschaling is halverwege gestopt ({0} textures klaar). De rest duurt {1} op deze computer. Het spel gebruikt elke voltooide texture al."]),
    ("Your texture pack ({0} textures) was made for the PC colours. The Modern look uses the PlayStation's colours and leaves it out. Upscale again for them ({1}), keep the pack for the PC colours, or play with the original textures?", [
        "Votre pack de textures ({0} textures) a été fait pour les couleurs PC. Le style Moderne utilise les couleurs PlayStation et s'en passe. Agrandir à nouveau pour elles ({1}), garder le pack pour les couleurs PC ou jouer avec les textures originales ?",
        "Dein Texturpaket ({0} Texturen) wurde für die PC-Farben gemacht. Der moderne Look nutzt die PlayStation-Farben und lässt es weg. Neu hochskalieren ({1}), das Paket für die PC-Farben behalten oder mit den Originaltexturen spielen?",
        "Tu paquete de texturas ({0} texturas) se hizo para los colores de PC. El aspecto Moderno usa los colores de PlayStation y no lo utiliza. ¿Escalar de nuevo para ellos ({1}), conservar el paquete para los colores de PC o jugar con las texturas originales?",
        "Il tuo pacchetto di texture ({0} texture) è stato creato per i colori PC. L'aspetto Moderno usa i colori PlayStation e non lo utilizza. Ripetere l'upscaling ({1}), mantenere il pacchetto per i colori PC o giocare con le texture originali?",
        "Je texturepakket ({0} textures) is gemaakt voor de pc-kleuren. De moderne stijl gebruikt de PlayStation-kleuren en slaat het over. Opnieuw opschalen ({1}), het pakket voor de pc-kleuren behouden of met de originele textures spelen?"]),
    ("measuring this computer's speed…", ["mesure de la vitesse de cet ordinateur…", "die Geschwindigkeit wird gemessen…", "midiendo la velocidad de este ordenador…", "misurazione della velocità del computer…", "de snelheid wordt gemeten…"]),
    ("not possible on this computer", ["impossible sur cet ordinateur", "auf diesem Computer nicht möglich", "no es posible en este ordenador", "non possibile su questo computer", "niet mogelijk op deze computer"]),
    ("{0} and {1} of disk space", ["{0} et {1} d'espace disque", "{0} und {1} Speicherplatz", "{0} y {1} de espacio en disco", "{0} e {1} di spazio su disco", "{0} en {1} schijfruimte"]),
    ("A texture pack is already installed ({0} textures). Keep it, or play with the original textures?", [
        "Un pack de textures est déjà installé ({0} textures). Le garder ou jouer avec les textures originales ?",
        "Ein Texturpaket ist schon installiert ({0} Texturen). Behalten oder mit den Originaltexturen spielen?",
        "Ya hay un paquete de texturas instalado ({0} texturas). ¿Conservarlo o jugar con las texturas originales?",
        "Un pacchetto di texture è già installato ({0} texture). Mantenerlo o giocare con le texture originali?",
        "Er is al een texturepakket geïnstalleerd ({0} textures). Behouden of met de originele textures spelen?"]),
    ("Upscale the game's textures 4x on this computer's graphics card? Measuring its speed…", [
        "Agrandir 4x les textures du jeu avec la carte graphique de cet ordinateur ? Mesure de sa vitesse…",
        "Die Texturen des Spiels mit der Grafikkarte dieses Computers 4x hochskalieren? Ihre Geschwindigkeit wird gemessen…",
        "¿Escalar las texturas del juego 4x con la tarjeta gráfica de este ordenador? Midiendo su velocidad…",
        "Fare l'upscaling 4x delle texture del gioco con la scheda grafica di questo computer? Misurazione della velocità…",
        "De textures van het spel 4x opschalen met de grafische kaart van deze computer? De snelheid wordt gemeten…"]),
    ("Upscaling needs a graphics card this computer does not offer ({0}). The game runs with its original textures.", [
        "L'agrandissement demande une carte graphique que cet ordinateur n'a pas ({0}). Le jeu fonctionne avec ses textures originales.",
        "Das Hochskalieren braucht eine Grafikkarte, die dieser Computer nicht hat ({0}). Das Spiel läuft mit seinen Originaltexturen.",
        "El escalado necesita una tarjeta gráfica que este ordenador no tiene ({0}). El juego funciona con sus texturas originales.",
        "L'upscaling richiede una scheda grafica che questo computer non ha ({0}). Il gioco funziona con le texture originali.",
        "Opschalen vraagt een grafische kaart die deze computer niet heeft ({0}). Het spel draait met zijn originele textures."]),
    ("Upscale the game's textures 4x on this computer's graphics card? It would take {0} here ({1} of disk space). You can stop at any time and continue later with {2}; finished textures are used at once, level by level.", [
        "Agrandir 4x les textures du jeu avec la carte graphique de cet ordinateur ? Il faudrait {0} ici ({1} d'espace disque). Vous pouvez arrêter à tout moment et continuer plus tard avec {2} ; les textures terminées servent aussitôt, niveau par niveau.",
        "Die Texturen des Spiels mit der Grafikkarte dieses Computers 4x hochskalieren? Das würde hier {0} dauern ({1} Speicherplatz). Du kannst jederzeit anhalten und später mit {2} weitermachen; fertige Texturen werden sofort benutzt, Level für Level.",
        "¿Escalar las texturas del juego 4x con la tarjeta gráfica de este ordenador? Aquí tardaría {0} ({1} de espacio en disco). Puedes parar cuando quieras y continuar más tarde con {2}; las texturas terminadas se usan al momento, nivel a nivel.",
        "Fare l'upscaling 4x delle texture del gioco con la scheda grafica di questo computer? Qui richiederebbe {0} ({1} di spazio su disco). Puoi fermarti in ogni momento e continuare più tardi con {2}; le texture pronte si usano subito, livello per livello.",
        "De textures van het spel 4x opschalen met de grafische kaart van deze computer? Dat duurt hier {0} ({1} schijfruimte). Je kunt altijd stoppen en later doorgaan met {2}; voltooide textures worden meteen gebruikt, level voor level."]),
    ("Upscale the game's textures 4x on this computer's graphics card? It takes {0} here and {1} of disk space. You can also do it later with {2}.", [
        "Agrandir 4x les textures du jeu avec la carte graphique de cet ordinateur ? Il faut {0} ici et {1} d'espace disque. Vous pouvez aussi le faire plus tard avec {2}.",
        "Die Texturen des Spiels mit der Grafikkarte dieses Computers 4x hochskalieren? Das dauert hier {0} und braucht {1} Speicherplatz. Du kannst es auch später mit {2} machen.",
        "¿Escalar las texturas del juego 4x con la tarjeta gráfica de este ordenador? Aquí tarda {0} y ocupa {1} de espacio en disco. También puedes hacerlo más tarde con {2}.",
        "Fare l'upscaling 4x delle texture del gioco con la scheda grafica di questo computer? Qui richiede {0} e {1} di spazio su disco. Puoi farlo anche più tardi con {2}.",
        "De textures van het spel 4x opschalen met de grafische kaart van deze computer? Dat duurt hier {0} en kost {1} schijfruimte. Je kunt het ook later doen met {2}."]),
    ("Upscaling on this computer is not available in this build yet. The game runs with its original textures.", [
        "L'agrandissement sur cet ordinateur n'est pas encore disponible dans cette version. Le jeu fonctionne avec ses textures originales.",
        "Hochskalieren auf diesem Computer gibt es in dieser Version noch nicht. Das Spiel läuft mit seinen Originaltexturen.",
        "El escalado en este ordenador aún no está disponible en esta versión. El juego funciona con sus texturas originales.",
        "L'upscaling su questo computer non è ancora disponibile in questa versione. Il gioco funziona con le texture originali.",
        "Opschalen op deze computer zit nog niet in deze versie. Het spel draait met zijn originele textures."]),
    ("Upscaling uses the 4x-UltraSharp model by Kim2091 (huggingface.co/Kim2091/UltraSharp), licensed CC BY-NC-SA 4.0: free for non-commercial use with credit to its author. The launcher downloads it once (67 MB) and checks it.", [
        "L'agrandissement utilise le modèle 4x-UltraSharp de Kim2091 (huggingface.co/Kim2091/UltraSharp), sous licence CC BY-NC-SA 4.0 : libre pour un usage non commercial en citant son auteur. Le lanceur le télécharge une fois (67 Mo) et le vérifie.",
        "Zum Hochskalieren dient das Modell 4x-UltraSharp von Kim2091 (huggingface.co/Kim2091/UltraSharp), Lizenz CC BY-NC-SA 4.0: frei für nicht kommerzielle Nutzung mit Namensnennung. Der Launcher lädt es einmal herunter (67 MB) und prüft es.",
        "El escalado usa el modelo 4x-UltraSharp de Kim2091 (huggingface.co/Kim2091/UltraSharp), con licencia CC BY-NC-SA 4.0: libre para uso no comercial citando a su autor. El lanzador lo descarga una vez (67 MB) y lo comprueba.",
        "L'upscaling usa il modello 4x-UltraSharp di Kim2091 (huggingface.co/Kim2091/UltraSharp), con licenza CC BY-NC-SA 4.0: libero per uso non commerciale citando l'autore. Il launcher lo scarica una volta (67 MB) e lo verifica.",
        "Opschalen gebruikt het model 4x-UltraSharp van Kim2091 (huggingface.co/Kim2091/UltraSharp), licentie CC BY-NC-SA 4.0: vrij voor niet-commercieel gebruik met naamsvermelding. De launcher downloadt het één keer (67 MB) en controleert het."]),
    ("From now on {0} starts the game at once. To change these choices, run {1}.", [
        "Désormais, {0} lance le jeu directement. Pour changer ces choix, lancez {1}.",
        "Ab jetzt startet {0} das Spiel sofort. Um etwas zu ändern, starte {1}.",
        "A partir de ahora, {0} inicia el juego al momento. Para cambiar estas opciones, ejecuta {1}.",
        "D'ora in poi {0} avvia subito il gioco. Per cambiare queste scelte, esegui {1}.",
        "Vanaf nu start {0} het spel meteen. Start {1} om deze keuzes te wijzigen."]),
    ("The languages and loading screens of both discs are used. Playing as the other disc builds the game again (a few minutes).", [
        "Les langues et les écrans de chargement des deux disques sont utilisés. Jouer avec l'autre disque reconstruit le jeu (quelques minutes).",
        "Sprachen und Ladebilder beider Discs werden benutzt. Als die andere Disc zu spielen baut das Spiel neu (ein paar Minuten).",
        "Se usan los idiomas y las pantallas de carga de ambos discos. Jugar como el otro disco vuelve a construir el juego (unos minutos).",
        "Si usano le lingue e le schermate di caricamento di entrambi i dischi. Giocare come l'altro disco ricrea il gioco (qualche minuto).",
        "De talen en laadschermen van beide schijven worden gebruikt. Spelen als de andere schijf bouwt het spel opnieuw (enkele minuten)."]),
    ("Add the other PC disc for its languages; its files are checked and kept next to this one's.", [
        "Ajoutez l'autre disque PC pour ses langues ; ses fichiers sont vérifiés et gardés à côté de ceux-ci.",
        "Füge die andere PC-Disc für ihre Sprachen hinzu; ihre Dateien werden geprüft und neben diesen aufbewahrt.",
        "Añade el otro disco de PC para tener sus idiomas; sus archivos se comprueban y se guardan junto a estos.",
        "Aggiungi l'altro disco PC per le sue lingue; i suoi file vengono verificati e tenuti accanto a questi.",
        "Voeg de andere pc-schijf toe voor de talen; de bestanden worden gecontroleerd en naast deze bewaard."]),
    ("Put the missing files into the downloads folder (MISSING.txt there lists their checksums and official links), or choose your own tools; then try again.", [
        "Mettez les fichiers manquants dans le dossier de téléchargement (MISSING.txt y indique leurs sommes et liens officiels) ou choisissez vos propres outils, puis réessayez.",
        "Lege die fehlenden Dateien in den Download-Ordner (MISSING.txt dort nennt Prüfsummen und offizielle Links) oder wähle eigene Tools; dann versuche es nochmal.",
        "Pon los archivos que faltan en la carpeta de descargas (MISSING.txt indica allí sus sumas y enlaces oficiales) o elige tus propias herramientas y reinténtalo.",
        "Metti i file mancanti nella cartella dei download (MISSING.txt elenca checksum e link ufficiali) o scegli i tuoi strumenti, poi riprova.",
        "Zet de ontbrekende bestanden in de downloadmap (MISSING.txt daar noemt controlesommen en officiële links) of kies eigen tools; probeer het dan opnieuw."]),
    ("This is not the right PC CD, or it cannot be read. Choose its disc image or its folder again.", [
        "Ce n'est pas le bon CD PC, ou il est illisible. Choisissez à nouveau son image disque ou son dossier.",
        "Das ist nicht die richtige PC-CD, oder sie ist nicht lesbar. Wähle ihr Disc-Image oder ihren Ordner noch einmal.",
        "Este no es el CD de PC correcto o no se puede leer. Elige de nuevo su imagen de disco o su carpeta.",
        "Questo non è il CD PC giusto, o non è leggibile. Scegli di nuovo la sua immagine disco o la sua cartella.",
        "Dit is niet de juiste pc-cd, of hij is niet leesbaar. Kies de schijfimage of de map opnieuw."]),
    ("The disc could not be copied. Check the disc and the free space, then try again.", [
        "Le disque n'a pas pu être copié. Vérifiez le disque et l'espace libre, puis réessayez.",
        "Die Disc konnte nicht kopiert werden. Prüfe die Disc und den freien Speicherplatz und versuche es nochmal.",
        "No se pudo copiar el disco. Comprueba el disco y el espacio libre y reinténtalo.",
        "Non è stato possibile copiare il disco. Controlla il disco e lo spazio libero, poi riprova.",
        "De schijf kon niet worden gekopieerd. Controleer de schijf en de vrije ruimte en probeer het opnieuw."]),
    ("The game could not be built. Try again; if it fails again, your own tools may help.", [
        "Le jeu n'a pas pu être construit. Réessayez ; en cas de nouvel échec, vos propres outils peuvent aider.",
        "Das Spiel konnte nicht gebaut werden. Versuche es nochmal; klappt es wieder nicht, helfen vielleicht eigene Tools.",
        "No se pudo construir el juego. Reinténtalo; si vuelve a fallar, puede ayudar usar tus propias herramientas.",
        "Non è stato possibile creare il gioco. Riprova; se non riesce ancora, i tuoi strumenti possono aiutare.",
        "Het spel kon niet worden gebouwd. Probeer het opnieuw; lukt het weer niet, dan kunnen eigen tools helpen."]),
    ("Use tools you installed yourself instead of downloading them. A version other than the pinned one is allowed; the build warns about it.", [
        "Utilisez des outils que vous avez installés au lieu de les télécharger. Une autre version que celle prévue est permise ; la construction le signale.",
        "Benutze selbst installierte Tools, statt sie herunterzuladen. Eine andere als die vorgesehene Version ist erlaubt; der Bau warnt davor.",
        "Usa herramientas que hayas instalado en vez de descargarlas. Se permite una versión distinta de la prevista; la construcción avisa de ello.",
        "Usa strumenti installati da te invece di scaricarli. È permessa una versione diversa da quella prevista; la creazione lo segnala.",
        "Gebruik zelf geïnstalleerde tools in plaats van ze te downloaden. Een andere dan de vastgelegde versie mag; de bouw waarschuwt ervoor."]),
    ("{0}: the build downloads the pinned version {1}. Choose a folder to use your own.", [
        "{0} : la version prévue {1} est téléchargée. Choisissez un dossier pour utiliser la vôtre.",
        "{0}: die vorgesehene Version {1} wird heruntergeladen. Wähle einen Ordner, um deine eigene zu benutzen.",
        "{0}: se descarga la versión prevista {1}. Elige una carpeta para usar la tuya.",
        "{0}: viene scaricata la versione prevista {1}. Scegli una cartella per usare la tua.",
        "{0}: de vastgelegde versie {1} wordt gedownload. Kies een map om je eigen versie te gebruiken."]),
    // rows and short texts
    ("Disc", ["Disque", "Disc", "Disco", "Disco", "Schijf"]),
    ("Textures", ["Textures", "Texturen", "Texturas", "Texture", "Textures"]),
    ("Upscaled ({0})", ["Agrandies ({0})", "Hochskaliert ({0})", "Escaladas ({0})", "Con upscaling ({0})", "Opgeschaald ({0})"]),
    ("Played", ["Utilisé", "Gespielt", "En uso", "In uso", "In gebruik"]),
    ("Data folder", ["Données", "Datenordner", "Carpeta de datos", "Cartella dati", "Gegevensmap"]),
    ("Build files", ["Fichiers générés", "Build-Dateien", "Compilación", "File di creazione", "Bouwbestanden"]),
    ("Missing:", ["Manquants :", "Es fehlen:", "Faltan:", "Mancano:", "Ontbreekt:"]),
    ("not set", ["non défini", "nicht gewählt", "sin elegir", "non impostato", "niet gekozen"]),
    ("download", ["télécharger", "Download", "descarga", "download", "download"]),
    ("error", ["erreur", "Fehler", "error", "errore", "fout"]),
    ("starting…", ["démarrage…", "startet…", "iniciando…", "avvio…", "starten…"]),
    ("Upscaling", ["Agrandissement", "Hochskalieren", "Escalando", "Upscaling", "Opschalen"]),
    ("Reading the textures", ["Lecture des textures du jeu", "Texturen des Spiels werden gelesen", "Leyendo las texturas del juego", "Lettura delle texture del gioco", "Textures van het spel lezen"]),
    ("levels done: {0} of {1}", ["niveaux terminés : {0} sur {1}", "fertige Level: {0} von {1}", "niveles listos: {0} de {1}", "livelli pronti: {0} di {1}", "levels klaar: {0} van {1}"]),
    ("about {0} min left", ["encore {0} min environ", "noch etwa {0} Min.", "quedan unos {0} min", "ancora circa {0} min", "nog ongeveer {0} min"]),
    ("about a minute left", ["encore une minute environ", "noch etwa eine Minute", "queda un minuto más o menos", "ancora circa un minuto", "nog ongeveer een minuut"]),
    ("about {0}-{1} minutes", ["environ {0}-{1} minutes", "etwa {0}-{1} Minuten", "unos {0}-{1} minutos", "circa {0}-{1} minuti", "ongeveer {0}-{1} minuten"]),
    ("about {0}-{1} hours", ["environ {0}-{1} heures", "etwa {0}-{1} Stunden", "unas {0}-{1} horas", "circa {0}-{1} ore", "ongeveer {0}-{1} uur"]),
    ("about {0} GB", ["environ {0} Go", "etwa {0} GB", "unos {0} GB", "circa {0} GB", "ongeveer {0} GB"]),
    ("about {0} MB", ["environ {0} Mo", "etwa {0} MB", "unos {0} MB", "circa {0} MB", "ongeveer {0} MB"]),
    // the build: its steps and what it is doing
    ("Download tools", ["Télécharger les outils", "Tools herunterladen", "Descargar herramientas", "Scaricare gli strumenti", "Tools downloaden"]),
    ("Unpack tools", ["Décompresser les outils", "Tools entpacken", "Descomprimir", "Estrarre gli strumenti", "Tools uitpakken"]),
    ("Read the game", ["Lire le jeu", "Spiel einlesen", "Leer el juego", "Leggere il gioco", "Spel inlezen"]),
    ("Generate code", ["Générer le code", "Code erzeugen", "Generar el código", "Generare il codice", "Code genereren"]),
    ("Compile", ["Compiler", "Kompilieren", "Compilar", "Compilare", "Compileren"]),
    ("Install", ["Installer", "Installieren", "Instalar", "Installare", "Installeren"]),
    ("Checking", ["Vérification", "Wird geprüft", "Comprobando", "Verifica", "Controleren"]),
    ("Downloading tools", ["Téléchargement des outils", "Tools werden heruntergeladen", "Descargando herramientas", "Download degli strumenti", "Tools downloaden"]),
    ("Unpacking tools", ["Décompression des outils", "Tools werden entpackt", "Descomprimiendo herramientas", "Estrazione degli strumenti", "Tools uitpakken"]),
    ("Installing Rust", ["Installation de Rust", "Rust wird installiert", "Instalando Rust", "Installazione di Rust", "Rust installeren"]),
    ("Reading the game program", ["Lecture du programme du jeu", "Das Spielprogramm wird gelesen", "Leyendo el programa del juego", "Lettura del programma del gioco", "Het spelprogramma lezen"]),
    ("Generating the game code", ["Génération du code du jeu", "Der Spielcode wird erzeugt", "Generando el código del juego", "Generazione del codice del gioco", "De spelcode genereren"]),
    ("Compiling", ["Compilation", "Wird kompiliert", "Compilando", "Compilazione", "Compileren"]),
    ("Installing", ["Installation", "Wird installiert", "Instalando", "Installazione", "Installeren"]),
    ("Cleaning up", ["Nettoyage", "Aufräumen", "Limpiando", "Pulizia", "Opruimen"]),
    ("less than a minute left", ["moins d'une minute restante", "noch weniger als eine Minute", "queda menos de un minuto", "meno di un minuto rimasto", "nog minder dan een minuut"]),
    ("about {0} h left", ["encore {0} h environ", "noch etwa {0} Std.", "quedan unas {0} h", "circa {0} h rimaste", "nog ongeveer {0} uur"]),
    ("waiting for the server", ["en attente du serveur", "der Server antwortet nicht gleich", "esperando al servidor", "in attesa del server", "wachten op de server"]),
    ("Your browser may be faster: Open folder, the links are in MISSING.txt there. Put the finished file into that folder, and the setup goes on with it by itself.",
        ["Votre navigateur est peut-être plus rapide : ouvrez le dossier, les liens s'y trouvent dans MISSING.txt. Placez le fichier terminé dans ce dossier, et l'installation continue toute seule.",
         "Dein Browser ist vielleicht schneller: Öffne den Ordner, die Links stehen dort in MISSING.txt. Lege die fertige Datei in diesen Ordner, dann geht die Einrichtung von selbst weiter.",
         "Puede que tu navegador sea más rápido: abre la carpeta, los enlaces están allí en MISSING.txt. Pon el archivo terminado en esa carpeta y la instalación sigue sola.",
         "Il tuo browser potrebbe essere più veloce: apri la cartella, i link sono lì in MISSING.txt. Metti il file completato in quella cartella e l'installazione prosegue da sola.",
         "Je browser is misschien sneller: open de map, de links staan daar in MISSING.txt. Zet het voltooide bestand in die map, dan gaat de installatie vanzelf verder."]),
    ("Building", ["Construction", "Wird gebaut", "Construyendo", "Creazione", "Bouwen"]),
    ("Downloading Python", ["Téléchargement de Python", "Python wird heruntergeladen", "Descargando Python", "Download di Python", "Python downloaden"]),
    ("Unpacking Python", ["Décompression de Python", "Python wird entpackt", "Descomprimiendo Python", "Estrazione di Python", "Python uitpakken"]),
    ("Preparing the source files", ["Préparation des fichiers source", "Die Quelldateien werden vorbereitet", "Preparando los archivos fuente", "Preparazione dei file sorgente", "De bronbestanden voorbereiden"]),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn holes(s: &str) -> Vec<char> { let c: Vec<char> = s.chars().collect(); let mut v: Vec<char> = c.windows(3).filter(|w| w[0] == '{' && w[2] == '}').map(|w| w[1]).collect(); v.sort(); v }

    #[test]
    fn the_columns_are_complete() {
        for (i, (en, t)) in TABLE.iter().enumerate() {
            assert!(!TABLE[..i].iter().any(|(k, _)| k == en), "twice: {en}");
            for s in t { assert!(!s.is_empty() && holes(s) == holes(en), "{en}: {s}"); assert_eq!(s.ends_with('…'), en.ends_with('…'), "{en}: {s}"); }
        }
    }

    /// every text the sources name has its row, and every row is used
    #[test]
    fn every_text_is_translated() {
        let src = [include_str!("ui.rs"), include_str!("build.rs"), include_str!("setup.rs"), include_str!("look.rs")].map(|s| s.split("#[cfg(test)]").next().unwrap()).concat();
        for f in ["tr(\"", "trf(\"", "trf(\n                \"", "hint = Some(\""] {
            for part in src.split(f).skip(1) { let k = part.split('"').next().unwrap(); assert!(TABLE.iter().any(|(e, _)| *e == k), "no translation: {k}"); }
        }
        // the words of the screens: ("Play", Act::Play)
        for part in src.split("\", Act::").map(|p| p.rsplit('"').next().unwrap()).filter(|k| !k.is_empty() && k.len() < 30 && !k.contains(['\n', '('])) { assert!(TABLE.iter().any(|(e, _)| *e == part), "no translation: {part}"); }
        for (k, _) in TABLE { assert!(src.contains(&format!("\"{}\"", k.replace('\n', "\\n"))), "not used: {k}"); }
    }

    #[test]
    fn values_are_put_in_once() {
        assert_eq!(fill("{1} of {0}", &[&"{1}", &2]), "2 of {1}");
        assert_eq!(fill("a {x} {9} {", &[&1]), "a {x} {9} {");
        assert_eq!((tr_in(2, "Play"), tr_in(0, "Play"), tr_in(9, "Play")), ("Spielen", "Play", "Play"));
        assert_eq!((code("DE"), code("pt")), (Some(2), None));
    }
}
