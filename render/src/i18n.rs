//! The port menu's own text in the game's language (2026-12-01):
//! English keys (the menu's literals), one column per language. The language is the game's
//! running one (0x9ca828: config.pc byte 8 at boot, or the PS1 language screen's choice), set when the menu opens.
//! 0 en, 1 fr, 2 de, 3 es, 4 it, 5 nl (the game's own order, its string resources). A missing string is English (our
//! own text, not disc data); a test keeps every column complete. Translations drafted by the local model, rewritten in
//! review (terms of each language's game menus; proper accents, all in the menu fonts).
use std::sync::atomic::{AtomicU8, Ordering};

static LANG: AtomicU8 = AtomicU8::new(0);

/// the language of the menu text from now on (the game's 0x9ca828; out of range = English)
pub fn set_lang(lang: u8) {
    LANG.store(if (lang as usize) <= COLS { lang } else { 0 }, Ordering::Relaxed);
}

pub fn lang() -> u8 {
    LANG.load(Ordering::Relaxed)
}

const COLS: usize = 5;

/// a menu string in the current language (English when the language is English or the key is unknown)
pub fn tr(en: &'static str) -> &'static str {
    tr_in(lang(), en)
}

pub fn tr_in(lang: u8, en: &'static str) -> &'static str {
    if lang == 0 || lang as usize > COLS {
        return en;
    }
    TABLE.iter().find(|(k, _)| *k == en).map(|(_, t)| t[lang as usize - 1]).unwrap_or(en)
}

/// a value text: an exact key, or "No. <n>" (the button layout); anything else (numbers, sizes, gauges) unchanged
pub fn tr_value(v: &str) -> String {
    tr_value_in(lang(), v)
}

pub fn tr_value_in(l: u8, v: &str) -> String {
    if l == 0 || l as usize > COLS {
        return v.to_string();
    }
    if let Some((_, t)) = TABLE.iter().find(|(k, _)| *k == v) {
        return t[l as usize - 1].to_string();
    }
    if let Some(n) = v.strip_prefix("No. ") {
        return tr_in(l, "No. {}").replace("{}", n);
    }
    v.to_string()
}

/// (English, [fr, de, es, it, nl])
pub const TABLE: &[(&str, [&str; COLS])] = &[
    // the values of the game's own fog distance, in its words
    ("Near", ["Proche", "Nah", "Cercano", "Bassa", "Kort"]),
    ("Normal", ["Normal", "Normal", "Normal", "Media", "Normaal"]),
    ("Far", ["Loin", "Weit", "Lejano", "Alta", "Ver"]),
    ("The game's own screen for the gamepad's buttons", ["L'écran du jeu pour les boutons de la manette", "Die Seite des Spiels für die Tasten des Controllers", "La pantalla del juego para los botones del mando", "La schermata del gioco per i tasti del controller", "Het scherm van het spel voor de knoppen van de controller"]),
    ("The game's own screen for the keys", ["L'écran du jeu pour les touches", "Die Seite des Spiels für die Tastatur", "La pantalla del juego para las teclas", "La schermata del gioco per la tastiera", "Het scherm van het spel voor de toetsen"]),
    ("How far away the fog begins", ["La distance où commence le brouillard", "Wie weit weg der Nebel beginnt", "A qué distancia empieza la niebla", "A che distanza comincia la nebbia", "Hoe ver weg de mist begint"]),
    ("Preset", ["Préréglage", "Voreinstellung", "Ajuste", "Preset", "Voorinstelling"]),
    ("Look", ["Apparence", "Aussehen", "Aspecto", "Aspetto", "Uiterlijk"]),
    ("Resolution", ["Résolution", "Auflösung", "Resolución", "Risoluzione", "Resolutie"]),
    ("Display", ["Affichage", "Anzeige", "Modo", "Schermo", "Weergave"]),
    ("Frame rate", ["Images/s", "Bildrate", "Fotogramas", "Fotogrammi", "Framerate"]),
    ("Anti-aliasing", ["Anticrénelage", "Kantenglättung", "Antialiasing", "Antialiasing", "Anti-aliasing"]),
    ("Fade-in", ["Fondu", "Einblenden", "Fundido", "Fade-in", "Infaden"]),
    ("Shadows", ["Ombres", "Schatten", "Sombras", "Ombre", "Schaduw"]),
    ("Language screen", ["Choix de langue", "Sprachauswahl", "Elegir idioma", "Scelta lingua", "Taalkeuze"]),
    ("Right stick camera", ["Caméra stick", "Stick-Kamera", "Cámara stick", "Camera levetta", "Stickcamera"]),
    ("Icon style", ["Icônes", "Symbolstil", "Iconos", "Stile icone", "Iconen"]),
    ("Button layout", ["Disposition", "Tastenbelegung", "Botones", "Disposizione tasti", "Knopindeling"]),
    ("Music Volume", ["Volume musique", "Musiklautstärke", "Volumen música", "Volume musica", "Muziekvolume"]),
    ("Sound FX", ["Effets sonores", "Soundeffekte", "Efectos", "Effetti sonori", "Geluidseffecten"]),
    ("Continue", ["Continuer", "Fortsetzen", "Continuar", "Continua", "Doorgaan"]),
    ("Quit Game", ["Quitter la partie", "Spiel beenden", "Salir del juego", "Esci dal gioco", "Spel verlaten"]),
    ("Widescreen", ["Écran large", "Breitbild", "Panorámico", "Panoramico", "Breedbeeld"]),
    ("HUD at edges", ["HUD aux bords", "HUD am Rand", "HUD en bordes", "HUD ai bordi", "HUD aan de rand"]),
    ("PS1 resolution", ["Résolution PS1", "PS1-Auflösung", "Resolución PS1", "Risoluzione PS1", "PS1-resolutie"]),
    ("BBLIT renderer", ["Rendu BBLIT", "BBLIT-Renderer", "Render BBLIT", "Render BBLIT", "BBLIT-renderer"]),
    ("Smooth motion", ["Mouvement fluide", "Flüssige Bewegung", "Movimiento fluido", "Movimento fluido", "Vloeiende beweging"]),
    ("High resolution", ["Haute résolution", "Hohe Auflösung", "Alta resolución", "Alta risoluzione", "Hoge resolutie"]),
    ("Perspective fix", ["Perspective corrigée", "Perspektivkorrektur", "Perspectiva correcta", "Prospettiva corretta", "Perspectiefcorrectie"]),
    ("Texture pack", ["Pack de textures", "Texturpaket", "Pack de texturas", "Pacchetto texture", "Texturepakket"]),
    ("PS1 brightness", ["Luminosité PS1", "PS1-Helligkeit", "Brillo PS1", "Luminosità PS1", "PS1-helderheid"]),
    ("PS1 transparency", ["Transparence PS1", "PS1-Transparenz", "Transparencia PS1", "Trasparenza PS1", "PS1-transparantie"]),
    ("PS1 colours", ["Couleurs PS1", "PS1-Farben", "Colores PS1", "Colori PS1", "PS1-kleuren"]),
    ("Fog", ["Brouillard", "Nebel", "Niebla", "Nebbia", "Mist"]),
    ("Haze", ["Brume", "Dunst", "Calima", "Foschia", "Nevel"]),
    ("Draw distance", ["Distance d'affichage", "Sichtweite", "Distancia visual", "Distanza visiva", "Zichtafstand"]),
    ("Wider activation", ["Activation élargie", "Weitere Aktivierung", "Activación amplia", "Attivazione ampia", "Ruimere activering"]),
    ("Decals", ["Décalcomanies", "Decals", "Calcomanías", "Decalcomanie", "Decals"]),
    ("Glows on surfaces", ["Lueurs sur surfaces", "Leuchten auf Flächen", "Brillos en superficies", "Bagliori superfici", "Oppervlaktegloed"]),
    ("Sky dome", ["Voûte céleste", "Himmelskuppel", "Cúpula celeste", "Volta celeste", "Hemelkoepel"]),
    ("No pop-in", ["Sans pop-in", "Kein Aufploppen", "Sin pop-in", "Niente pop-in", "Geen pop-in"]),
    ("Whole quads", ["Quads entiers", "Ganze Vierecke", "Cuadriláteros enteros", "Quadrilateri interi", "Hele vierhoeken"]),
    ("Title logo depth", ["Profondeur du logo", "Logo-Tiefe", "Profundidad del logo", "Profondità del logo", "Diepte van het logo"]),
    ("More actors", ["Plus de personnages", "Mehr Figuren", "Más personajes", "Più personaggi", "Meer personages"]),
    ("Sound fixes", ["Corrections du son", "Tonkorrekturen", "Correcciones de sonido", "Correzioni audio", "Geluidscorrecties"]),
    ("Right sound sides", ["Bons côtés du son", "Richtige Tonseiten", "Lados del sonido", "Lati del suono", "Juiste geluidskant"]),
    ("PS1 sound levels", ["Niveaux sonores PS1", "PS1-Lautstärken", "Niveles de sonido PS1", "Livelli audio PS1", "PS1-geluidsniveaus"]),
    ("Music plays on", ["La musique continue", "Musik läuft weiter", "La música continúa", "La musica continua", "Muziek speelt door"]),
    ("Hide stray objects", ["Masquer les objets isolés", "Verirrte Objekte ausblenden", "Ocultar objetos sueltos", "Nascondi oggetti isolati", "Losse objecten verbergen"]),
    ("Darker pause", ["Pause plus sombre", "Dunklere Pause", "Pausa más oscura", "Pausa più scura", "Donkerder pauze"]),
    ("Rumble", ["Vibrations", "Vibration", "Vibración", "Vibrazione", "Trillen"]),
    ("Weak", ["Faible", "Schwach", "Débil", "Debole", "Zwak"]),
    ("The controller shakes as on the PlayStation", ["La manette vibre comme sur PlayStation", "Der Controller vibriert wie auf der PlayStation", "El mando vibra como en PlayStation", "Il controller vibra come su PlayStation", "De controller trilt zoals op de PlayStation"]),
    ("Letter shadow", ["Ombre des lettres", "Schriftschatten", "Sombra de letras", "Ombra delle lettere", "Letterschaduw"]),
    ("Extra", ["Extra", "Extra", "Extra", "Extra", "Extra"]),
    ("A dark edge on the letters; Extra also shades them from light to dark", ["Un bord sombre aux lettres ; Extra les ombre aussi du clair au foncé", "Ein dunkler Rand an den Buchstaben; Extra schattiert sie auch von hell nach dunkel", "Un borde oscuro en las letras; Extra también las sombrea de claro a oscuro", "Un bordo scuro alle lettere; Extra le sfuma anche da chiaro a scuro", "Een donkere rand aan de letters; Extra schaduwt ze ook van licht naar donker"]),
    // the Extras row (2026-12-01); Italian short to fit the row ("Schermate di caricamento" 125 > 116)
    // finding 12 (2026-12-05): the background pause
    ("Pause in Background", ["Pause en arrière-plan", "Pause im Hintergrund", "Pausa sin foco", "Pausa in background", "Pauze op achtergrond"]),
    ("The game stops and goes silent while its window is not in front, as the original", ["Le jeu s'arrête et se tait quand sa fenêtre n'est pas au premier plan, comme l'original", "Das Spiel hält an und verstummt, solange sein Fenster nicht vorne ist, wie das Original", "El juego se detiene y se calla mientras su ventana no está delante, como el original", "Il gioco si ferma e tace quando la finestra non è in primo piano, come l'originale", "Het spel stopt en zwijgt zolang het venster niet vooraan staat, zoals het origineel"]),
    ("Loading Screens", ["Écrans de chargement", "Ladebildschirme", "Pantallas de carga", "Caricamenti", "Laadschermen"]),
    ("Loading screens stay 3 seconds, as the logos", ["Les écrans de chargement restent 3 s, comme les logos", "Ladebildschirme bleiben 3 Sekunden, wie die Logos", "Las pantallas de carga duran 3 segundos, como los logos", "Le schermate di caricamento restano 3 secondi, come i loghi", "Laadschermen blijven 3 seconden, zoals de logo's"]),
    // the title panel's descriptions (the save-file and save screens; 2026-12-02)
    ("Play from this save file", ["Jouer avec cette sauvegarde", "Mit diesem Spielstand spielen", "Jugar con esta partida", "Gioca con questo salvataggio", "Spelen vanaf deze opslag"]),
    ("Video, sound and controls", ["Image, son et commandes", "Bild, Ton und Steuerung", "Vídeo, sonido y controles", "Video, audio e comandi", "Beeld, geluid en besturing"]),
    ("Back to the save files", ["Retour aux sauvegardes", "Zurück zu den Spielständen", "Volver a las partidas", "Torna ai salvataggi", "Terug naar de opslag"]),
    ("Load the chosen save file", ["Charger la sauvegarde choisie", "Den gewählten Spielstand laden", "Cargar la partida elegida", "Carica il salvataggio scelto", "De gekozen opslag laden"]),
    ("Start a new game", ["Commencer une nouvelle partie", "Ein neues Spiel beginnen", "Empezar una partida nueva", "Inizia una nuova partita", "Een nieuw spel beginnen"]),
    ("Quit to the desktop", ["Quitter vers le bureau", "Zum Desktop beenden", "Salir al escritorio", "Esci al desktop", "Afsluiten naar het bureaublad"]),
    ("Choose a save file", ["Choisissez une sauvegarde", "Wähle einen Spielstand", "Elige una partida", "Scegli un salvataggio", "Kies een opslag"]),
    // "English speech" (eu10-gating step 3)
    ("English speech", ["Voix anglaises", "Englische Sprache", "Voces en inglés", "Voci in inglese", "Engelse stemmen"]),
    ("Voices in English, texts in your language (from the next level)", ["Voix en anglais, textes dans votre langue (au prochain niveau)", "Stimmen auf Englisch, Texte in deiner Sprache (ab dem nächsten Level)", "Voces en inglés, textos en tu idioma (desde el siguiente nivel)", "Voci in inglese, testi nella tua lingua (dal livello successivo)", "Stemmen in het Engels, teksten in je eigen taal (vanaf het volgende level)"]),
    // the font toggles, own features apart from "New menus" (branch r1-loading-43 d25571f)
    ("New font: menus", ["Police neuve : menus", "Neue Schrift: Menüs", "Fuente nueva: menús", "Nuovo font: menu", "Nieuw font: menu's"]),
    ("New font: game texts", ["Police neuve : textes", "Neue Schrift: Texte", "Fuente nueva: textos", "Nuovo font: testi", "Nieuw font: teksten"]),
    ("Select / F10: Settings", ["Select / F10 : Réglages", "Select / F10: Einstellungen", "Select / F10: Ajustes", "Select / F10: Impostazioni", "Select / F10: Instellingen"]),
    ("New menus", ["Nouveaux menus", "Neue Menüs", "Menús nuevos", "Nuovi menu", "Nieuwe menu's"]),
    ("Keep my button layout", ["Garder ma disposition", "Belegung behalten", "Mantener mis botones", "Mantieni i miei tasti", "Mijn knoppen houden"]),
    ("The port's own title and pause menus instead of the game's", ["Les menus titre et pause du portage au lieu de ceux du jeu", "Titel- und Pausenmenü des Ports statt der des Spiels", "Los menús de título y pausa del port en lugar de los del juego", "I menu titolo e pausa del port invece di quelli del gioco", "De titel- en pauzemenu's van de port in plaats van die van het spel"]),
    ("Keep your button layout when a new game or a save resets it", ["Garder votre disposition des touches quand une nouvelle partie ou une sauvegarde la remet à zéro", "Deine Tastenbelegung behalten, wenn ein neues Spiel oder ein Spielstand sie zurücksetzt", "Mantener tu disposición de botones cuando una partida nueva o una guardada la restablece", "Mantieni la tua disposizione dei tasti quando una nuova partita o un salvataggio la reimposta", "Je knopindeling houden als een nieuw spel of een opslag hem terugzet"]),
    ("The title menus in the new font instead of the game's letters", ["Les menus du titre avec la nouvelle police au lieu des lettres du jeu", "Die Titelmenüs in der neuen Schrift statt mit den Buchstaben des Spiels", "Los menús del título con la fuente nueva en vez de las letras del juego", "I menu del titolo con il nuovo font invece delle lettere del gioco", "De titelmenu's in het nieuwe lettertype in plaats van de letters van het spel"]),
    ("Texts in the levels in the new font instead of the game's letters", ["Les textes des niveaux avec la nouvelle police au lieu des lettres du jeu", "Die Texte in den Levels in der neuen Schrift statt mit den Buchstaben des Spiels", "Los textos de los niveles con la fuente nueva en vez de las letras del juego", "I testi dei livelli con il nuovo font invece delle lettere del gioco", "De teksten in de levels in het nieuwe lettertype in plaats van de letters van het spel"]),
    ("New textures", ["Nouvelles textures", "Neue Texturen", "Texturas nuevas", "Nuove texture", "Nieuwe textures"]),
    ("Analog walk", ["Marche analogique", "Analoges Gehen", "Andar analógico", "Camminata analogica", "Analoog lopen"]),
    ("Jump buffer", ["Saut anticipé", "Sprungpuffer", "Salto anticipado", "Salto anticipato", "Sprongbuffer"]),
    ("Swap camera triggers", ["Inverser gâchettes", "Trigger tauschen", "Invertir gatillos", "Inverti grilletti", "Triggers wisselen"]),
    ("Button icons", ["Icônes des boutons", "Tastensymbole", "Iconos de botones", "Icone dei tasti", "Knoppictogrammen"]),
    ("Feet on the ground", ["Pieds au sol", "Füße am Boden", "Pies en el suelo", "Piedi a terra", "Voeten op de grond"]),
    ("Corrected HUD", ["HUD corrigé", "Korrigiertes HUD", "HUD corregido", "HUD corretto", "Gecorrigeerd HUD"]),
    ("PS1 draw order", ["Ordre d'affichage PS1", "Reihenfolge PS1", "Orden de dibujo PS1", "Ordine di disegno PS1", "PS1-tekenvolgorde"]),
    ("PS1 sounds", ["Sons PS1", "PS1-Sounds", "Sonidos PS1", "Suoni PS1", "PS1-geluiden"]),
    ("PS1 speech", ["Voix PS1", "PS1-Sprache", "Voces PS1", "Voci PS1", "PS1-stemmen"]),
    ("Original", ["Original", "Original", "Original", "Originale", "Origineel"]),
    ("Modern", ["Moderne", "Modern", "Moderno", "Moderno", "Modern"]),
    ("Custom", ["Personnalisé", "Benutzerdefiniert", "Personalizado", "Personalizzato", "Aangepast"]),
    ("PC", ["PC", "PC", "PC", "PC", "PC"]),
    ("PS1", ["PS1", "PS1", "PS1", "PS1", "PS1"]),
    ("Fullscreen", ["Plein écran", "Vollbild", "Pantalla completa", "Schermo intero", "Volledig scherm"]),
    ("Windowed", ["Fenêtre", "Fenster", "Ventana", "Finestra", "Venster"]),
    ("Off", ["Non", "Aus", "No", "No", "Uit"]),
    ("On", ["Oui", "An", "Sí", "Sì", "Aan"]),
    ("Soft fast", ["Douce rapide", "Weich schnell", "Suave rápida", "Morbida veloce", "Zacht snel"]),
    ("Soft slow", ["Douce lente", "Weich langsam", "Suave lenta", "Morbida lenta", "Zacht langzaam"]),
    ("Soft", ["Douce", "Weich", "Suave", "Morbida", "Zacht"]),
    ("Never", ["Jamais", "Nie", "Nunca", "Mai", "Nooit"]),
    ("Always", ["Toujours", "Immer", "Siempre", "Sempre", "Altijd"]),
    ("Once", ["Une fois", "Einmal", "Una vez", "Una volta", "Eenmaal"]),
    ("First start", ["Premier lancement", "Erster Start", "Primer inicio", "Primo avvio", "Eerste start"]),
    ("Every start", ["Chaque lancement", "Jeder Start", "Cada inicio", "Ogni avvio", "Elke start"]),
    ("Drop shadows", ["Ombres portées", "Schlagschatten", "Proyectadas", "Ombre proiettate", "Slagschaduwen"]),
    ("Ray-traced", ["Lancer de rayons", "Raytracing", "Trazado de rayos", "Ray tracing", "Raytracing"]),
    ("Digital", ["Numérique", "Digital", "Digital", "Digitale", "Digitaal"]),
    ("Analog", ["Analogique", "Analog", "Analógico", "Analogico", "Analoog"]),
    ("Auto", ["Auto", "Auto", "Auto", "Auto", "Auto"]),
    ("PlayStation", ["PlayStation", "PlayStation", "PlayStation", "PlayStation", "PlayStation"]),
    ("Xbox", ["Xbox", "Xbox", "Xbox", "Xbox", "Xbox"]),
    ("Nintendo", ["Nintendo", "Nintendo", "Nintendo", "Nintendo", "Nintendo"]),
    ("Keyboard", ["Clavier", "Tastatur", "Teclado", "Tastiera", "Toetsenbord"]),
    ("No. {}", ["N. {}", "Nr. {}", "N.º {}", "N. {}", "Nr. {}"]),
    ("Back to the game", ["Retour au jeu", "Zurück zum Spiel", "Volver al juego", "Torna al gioco", "Terug naar het spel"]),
    ("Volume of the music", ["Volume de la musique", "Lautstärke der Musik", "Volumen de la música", "Volume della musica", "Volume van de muziek"]),
    ("Volume of the sound effects", ["Volume des effets sonores", "Lautstärke der Soundeffekte", "Volumen de los efectos", "Volume degli effetti sonori", "Volume van de geluidseffecten"]),
    ("Leave the level for the title screen", ["Quitter le niveau pour l'écran titre", "Level verlassen, zurück zum Titelbild", "Salir del nivel a la pantalla de título", "Lascia il livello per la schermata iniziale", "Level verlaten voor het titelscherm"]),
    // pause-menu audit 2026-12-02: rows that do nothing with the chosen renderer (portmenu::NEEDS_BBLIT / ALWAYS_BBLIT)
    ("Needs the BBLIT renderer (Graphics)", ["Nécessite le rendu BBLIT (Graphismes)", "Braucht den BBLIT-Renderer (Grafik)", "Requiere el renderizador BBLIT (Gráficos)", "Richiede il renderer BBLIT (Grafica)", "Vereist de BBLIT-renderer (Grafisch)"]),
    // the texture pack of the other colours (portmenu::PACK_PC / PACK_PS1, 2026-12-02)
    ("The texture pack was made for the PC colours (PS1 colours off)", ["Le pack de textures a été fait pour les couleurs PC (couleurs PS1 désactivées)", "Das Texturpaket wurde für die PC-Farben gemacht (PS1-Farben aus)", "El pack de texturas se hizo para los colores de PC (colores de PS1 desactivados)", "Il pacchetto di texture è stato creato per i colori PC (colori PS1 disattivati)", "Het texturepakket is gemaakt voor de pc-kleuren (PS1-kleuren uit)"]),
    ("The texture pack was made for the PS1 colours (PS1 colours on)", ["Le pack de textures a été fait pour les couleurs PS1 (couleurs PS1 activées)", "Das Texturpaket wurde für die PS1-Farben gemacht (PS1-Farben an)", "El pack de texturas se hizo para los colores de PS1 (colores de PS1 activados)", "Il pacchetto di texture è stato creato per i colori PS1 (colori PS1 attivati)", "Het texturepakket is gemaakt voor de PS1-kleuren (PS1-kleuren aan)"]),
    ("Always on with the BBLIT renderer", ["Toujours actif avec le rendu BBLIT", "Mit dem BBLIT-Renderer immer an", "Siempre activo con el renderizador BBLIT", "Sempre attivo con il renderer BBLIT", "Altijd aan met de BBLIT-renderer"]),
    ("Original is the lightest; Modern: the enhanced look (needs a stronger graphics card)", ["Original est le plus léger ; Moderne : le rendu amélioré (carte graphique plus puissante)", "Original ist am leichtesten; Modern: die verbesserte Optik (braucht eine stärkere Grafikkarte)", "Original es el más ligero; Moderno: el aspecto mejorado (requiere una gráfica más potente)", "Originale è il più leggero; Moderno: la grafica migliorata (serve una scheda video più potente)", "Origineel is het lichtst; Modern: de verbeterde look (vraagt een sterkere videokaart)"]),
    ("The original look of the PC or the PlayStation version", ["L'aspect d'origine de la version PC ou PlayStation", "Das Originalaussehen der PC- oder PlayStation-Fassung", "El aspecto original de la versión PC o PlayStation", "L'aspetto originale della versione PC o PlayStation", "Het originele uiterlijk van de pc- of PlayStation-versie"]),
    ("Size of the window or the fullscreen mode", ["Taille de la fenêtre ou du mode plein écran", "Größe des Fensters oder des Vollbilds", "Tamaño de la ventana o de la pantalla completa", "Dimensioni della finestra o dello schermo intero", "Grootte van het venster of het volledige scherm"]),
    ("Fullscreen or a window", ["Plein écran ou fenêtre", "Vollbild oder Fenster", "Pantalla completa o ventana", "Schermo intero o finestra", "Volledig scherm of venster"]),
    ("Frame rate limit; Vsync follows the display", ["Limite d'images/s ; Vsync suit l'écran", "Bildratengrenze; Vsync folgt dem Bildschirm", "Límite de fotogramas; Vsync sigue a la pantalla", "Limite fotogrammi; Vsync segue lo schermo", "Framerate-limiet; Vsync volgt het scherm"]),
    ("MSAA edges, + alpha coverage for cut-outs, SSAA all, SMAA cheap, FSR 1 renders smaller and upscales", ["MSAA bords, + alpha coverage pour les découpes, SSAA tout, SMAA léger, FSR 1 rend plus petit et agrandit", "MSAA Kanten, + Alpha-Coverage für Ausschnitte, SSAA alles, SMAA günstig, FSR 1 rechnet kleiner und skaliert hoch", "MSAA bordes, + alpha coverage para recortes, SSAA todo, SMAA ligero, FSR 1 renderiza menor y escala", "MSAA bordi, + alpha coverage per i ritagli, SSAA tutto, SMAA leggero, FSR 1 rende più piccolo e ingrandisce", "MSAA randen, + alpha coverage voor uitsnedes, SSAA alles, SMAA licht, FSR 1 rendert kleiner en schaalt op"]),
    ("Objects fade in instead of popping up", ["Les objets apparaissent en fondu au lieu de surgir", "Objekte blenden ein, statt aufzuploppen", "Los objetos aparecen con fundido, sin saltos", "Gli oggetti appaiono in dissolvenza invece di comparire di colpo", "Objecten faden in in plaats van op te duiken"]),
    ("The game's own shadows, or soft drop shadows on the ground", ["Les ombres du jeu, ou des ombres portées douces au sol", "Die Schatten des Spiels oder weiche Schlagschatten am Boden", "Las sombras del juego o sombras suaves en el suelo", "Le ombre del gioco o morbide ombre proiettate a terra", "De eigen schaduwen van het spel of zachte slagschaduwen op de grond"]),
    ("The choice of the game's language when the game starts", ["Choix de la langue du jeu au lancement", "Die Auswahl der Spielsprache beim Start des Spiels", "La elección del idioma del juego al iniciarlo", "La scelta della lingua del gioco all'avvio", "De keuze van de taal van het spel bij het starten"]),
    ("The PS1's language choice at start; Every start brings it back (needs the PS1 disc imported)", ["Choix de la langue de la PS1 au lancement ; Chaque lancement le rouvre (disque PS1 importé requis)", "Die Sprachauswahl der PS1 beim Start; Jeder Start zeigt sie wieder (PS1-Disc muss importiert sein)", "La elección de idioma de PS1 al iniciar; Cada inicio la repite (requiere el disco de PS1 importado)", "La scelta della lingua della PS1 all'avvio; Ogni avvio la ripropone (serve il disco PS1 importato)", "De taalkeuze van de PS1 bij de start; Elke start toont hem opnieuw (PS1-schijf moet geïmporteerd zijn)"]),
    ("Turn the camera with the right stick", ["Tourner la caméra avec le stick droit", "Kamera mit dem rechten Stick drehen", "Girar la cámara con el stick derecho", "Ruota la camera con la levetta destra", "Draai de camera met de rechterstick"]),
    ("Which controller's button pictures are shown", ["Les boutons de quelle manette sont affichés", "Welche Controller-Tasten angezeigt werden", "Qué botones de mando se muestran", "Quali tasti del controller vengono mostrati", "Welke controllerknoppen worden getoond"]),
    ("Opens the controller configuration screen", ["Ouvre l'écran de configuration de la manette", "Öffnet die Controller-Einstellungen", "Abre la configuración del mando", "Apre la configurazione del controller", "Opent het controllerinstellingenscherm"]),
    ("The game's four button configurations", ["Les quatre configurations de boutons du jeu", "Die vier Tastenbelegungen des Spiels", "Las cuatro configuraciones de botones del juego", "Le quattro configurazioni dei tasti del gioco", "De vier knopindelingen van het spel"]),
    ("Shows more of the scene; actors at the sides stay active (changes gameplay)", ["Montre plus de la scène ; les acteurs sur les côtés restent actifs (change le jeu)", "Zeigt mehr von der Szene; Figuren an den Seiten bleiben aktiv (ändert das Spiel)", "Muestra más de la escena; los personajes de los lados siguen activos (cambia el juego)", "Mostra più scena; i personaggi ai lati restano attivi (cambia il gioco)", "Toont meer van de scène; figuren aan de zijkanten blijven actief (verandert het spel)"]),
    ("Counters at the edges of wide screens", ["Compteurs aux bords des écrans larges", "Zähler an den Rändern breiter Bildschirme", "Contadores en los bordes de pantallas anchas", "Contatori ai bordi degli schermi larghi", "Tellers aan de randen van brede schermen"]),
    ("Draws at the PlayStation's 512 x 256", ["Affiche en 512 x 256 comme la PlayStation", "Zeichnet in 512 x 256 wie die PlayStation", "Dibuja a 512 x 256 como la PlayStation", "Disegna a 512 x 256 come la PlayStation", "Tekent in 512 x 256 zoals de PlayStation"]),
    ("BBLIT-Remaster's renderer; off draws as the original", ["Le rendu de BBLIT-Remaster ; désactivé, comme l'original", "Der Renderer von BBLIT-Remaster; aus = wie das Original", "El render de BBLIT-Remaster; desactivado dibuja como el original", "Il render di BBLIT-Remaster; disattivato disegna come l'originale", "De renderer van BBLIT-Remaster; uit tekent zoals het origineel"]),
    ("Extra frames between the game's steps", ["Images en plus entre les étapes du jeu", "Zusätzliche Bilder zwischen den Spielschritten", "Fotogramas extra entre los pasos del juego", "Fotogrammi extra tra i passi del gioco", "Extra beelden tussen de stappen van het spel"]),
    ("Draws at the window's size, not the game's 512 x 384", ["Affiche à la taille de la fenêtre, pas en 512 x 384", "Zeichnet in Fenstergröße statt in 512 x 384", "Dibuja al tamaño de la ventana, no a 512 x 384", "Disegna alla dimensione della finestra, non a 512 x 384", "Tekent op venstergrootte, niet in 512 x 384"]),
    ("Textures without the original's warping", ["Textures sans la déformation d'origine", "Texturen ohne das Verzerren des Originals", "Texturas sin la deformación del original", "Texture senza la distorsione dell'originale", "Textures zonder de vervorming van het origineel"]),
    ("Upscaled textures, when the pack is installed", ["Textures agrandies, si le pack est installé", "Hochskalierte Texturen, wenn das Paket installiert ist", "Texturas escaladas, si el pack está instalado", "Texture ingrandite, se il pacchetto è installato", "Opgeschaalde textures, als het pakket geïnstalleerd is"]),
    ("Brighter world colours, as on the PlayStation", ["Couleurs plus vives, comme sur PlayStation", "Hellere Farben der Welt, wie auf der PlayStation", "Colores más brillantes, como en PlayStation", "Colori più luminosi, come su PlayStation", "Helderdere kleuren, zoals op de PlayStation"]),
    ("The PlayStation's texture colours, without the PC's colour grading", ["Les couleurs des textures de la PlayStation, sans l'étalonnage du PC", "Die Texturfarben der PlayStation, ohne die Farbanpassung des PCs", "Los colores de textura de PlayStation, sin el ajuste de color del PC", "I colori delle texture della PlayStation, senza la correzione colore del PC", "De textuurkleuren van de PlayStation, zonder de kleurcorrectie van de pc"]),
    ("The PlayStation's glows and see-through effects", ["Les lueurs et effets transparents de la PlayStation", "Leuchten und Durchsicht-Effekte der PlayStation", "Los brillos y transparencias de PlayStation", "I bagliori e le trasparenze della PlayStation", "De gloed- en doorzichteffecten van de PlayStation"]),
    ("Fog fades the far scene, as BBLIT-Remaster", ["Le brouillard estompe le lointain, comme BBLIT-Remaster", "Nebel blendet die Ferne aus, wie BBLIT-Remaster", "La niebla difumina lo lejano, como BBLIT-Remaster", "La nebbia sfuma lo sfondo, come BBLIT-Remaster", "Mist vervaagt de verte, zoals BBLIT-Remaster"]),
    ("Coloured haze in the levels that have it", ["Brume colorée dans les niveaux qui en ont", "Farbiger Dunst in den Levels, die ihn haben", "Calima de color en los niveles que la tienen", "Foschia colorata nei livelli che la prevedono", "Gekleurde nevel in de levels die hem hebben"]),
    ("Draws things further away", ["Affiche les choses plus loin", "Zeichnet Dinge in größerer Entfernung", "Dibuja cosas más lejanas", "Disegna le cose più lontano", "Tekent dingen verder weg"]),
    ("Enemies and objects start moving from farther away (changes gameplay)", ["Ennemis et objets s'activent de plus loin (change le jeu)", "Gegner und Objekte erwachen aus größerer Entfernung (ändert das Spiel)", "Enemigos y objetos despiertan desde más lejos (cambia el juego)", "Nemici e oggetti si attivano da più lontano (cambia il gioco)", "Vijanden en objecten worden verder weg actief (verandert het spel)"]),
    ("Holes and flat marks lie cleanly on the ground", ["Trous et marques plates bien posés au sol", "Löcher und flache Markierungen liegen sauber am Boden", "Agujeros y marcas planas limpias sobre el suelo", "Buchi e segni piatti ben aderenti al terreno", "Gaten en platte markeringen liggen netjes op de grond"]),
    ("Glows on surfaces without flicker or cut-outs", ["Lueurs sur les surfaces sans scintillement ni découpe", "Leuchten auf Flächen ohne Flimmern oder Lücken", "Brillos en superficies sin parpadeos ni recortes", "Bagliori sulle superfici senza sfarfallii né tagli", "Gloed op oppervlakken zonder flikkeren of uitsnedes"]),
    ("The sky is drawn behind everything", ["Le ciel est dessiné derrière tout le reste", "Der Himmel wird hinter allem gezeichnet", "El cielo se dibuja detrás de todo", "Il cielo viene disegnato dietro tutto", "De lucht wordt achter alles getekend"]),
    ("Walls and floors no longer vanish at the edges", ["Murs et sols ne disparaissent plus aux bords", "Wände und Böden verschwinden nicht mehr am Rand", "Paredes y suelos ya no desaparecen en los bordes", "Muri e pavimenti non spariscono più ai bordi", "Muren en vloeren verdwijnen niet meer aan de randen"]),
    ("No split triangles on wide screens", ["Pas de triangles coupés sur écran large", "Keine geteilten Dreiecke auf breiten Bildschirmen", "Sin triángulos partidos en pantallas anchas", "Niente triangoli spezzati sugli schermi larghi", "Geen gesplitste driehoeken op brede schermen"]),
    ("The title's logo in front of the time machine", ["Le logo du titre devant la machine à voyager dans le temps", "Das Titellogo vor der Zeitmaschine", "El logo del título delante de la máquina del tiempo", "Il logo del titolo davanti alla macchina del tempo", "Het titellogo voor de tijdmachine"]),
    ("Room for more characters on screen", ["Plus de personnages à l'écran", "Platz für mehr Figuren im Bild", "Espacio para más personajes en pantalla", "Spazio per più personaggi sullo schermo", "Ruimte voor meer personages in beeld"]),
    ("Looping sounds stop when you walk away", ["Les sons en boucle s'arrêtent quand on s'éloigne", "Schleifen-Sounds enden, wenn man weggeht", "Los sonidos en bucle paran al alejarse", "I suoni in loop si fermano quando ti allontani", "Herhalende geluiden stoppen als je wegloopt"]),
    ("Sounds come from the side their source is on", ["Les sons viennent du côté de leur source", "Töne kommen von der Seite ihrer Quelle", "Los sonidos vienen del lado de su origen", "I suoni arrivano dal lato della sorgente", "Geluiden komen van de kant van hun bron"]),
    ("Sounds get softer with distance as on the PlayStation", ["Les sons faiblissent avec la distance comme sur PlayStation", "Töne werden mit der Entfernung leiser wie auf der PlayStation", "Los sonidos bajan con la distancia como en PlayStation", "I suoni calano con la distanza come su PlayStation", "Geluiden worden zachter met de afstand, zoals op de PlayStation"]),
    ("The music does not start again after each death", ["La musique ne recommence pas après chaque mort", "Die Musik beginnt nicht nach jedem Tod von vorn", "La música no vuelve a empezar tras cada muerte", "La musica non ricomincia dopo ogni morte", "De muziek begint niet opnieuw na elke dood"]),
    ("No far objects of rooms that are not in the picture", ["Pas d'objets lointains de salles absentes de l'image", "Keine fernen Objekte aus Räumen, die nicht im Bild sind", "Sin objetos lejanos de salas que no están en la imagen", "Niente oggetti lontani di stanze non inquadrate", "Geen verre objecten uit kamers die niet in beeld zijn"]),
    ("The pause darkens the picture without a grey veil", ["La pause assombrit l'image sans voile gris", "Die Pause macht das Bild dunkler, ohne grauen Schleier", "La pausa oscurece la imagen sin velo gris", "La pausa scurisce l'immagine senza velo grigio", "De pauze maakt het beeld donkerder zonder grijze sluier"]),
    ("Cleaner icons, copyright line and logo fill", ["Icônes, ligne de copyright et logo plus nets", "Sauberere Symbole, Copyright-Zeile und Logofüllung", "Iconos, línea de copyright y logo más limpios", "Icone, riga del copyright e logo più puliti", "Strakkere pictogrammen, copyrightregel en logovulling"]),
    ("Walk speed follows how far the stick is pushed", ["La vitesse suit l'inclinaison du stick", "Gehtempo folgt der Auslenkung des Sticks", "La velocidad sigue la inclinación del stick", "La velocità segue l'inclinazione della levetta", "Loopsnelheid volgt hoe ver de stick is geduwd"]),
    ("A jump pressed just before landing still counts (changes gameplay)", ["Un saut pressé juste avant l'atterrissage compte (change le jeu)", "Ein Sprung kurz vor der Landung zählt noch (ändert das Spiel)", "Un salto pulsado justo antes de aterrizar cuenta (cambia el juego)", "Un salto premuto poco prima di atterrare vale (cambia il gioco)", "Een sprong vlak voor de landing telt nog (verandert het spel)"]),
    ("Swaps the left and right camera triggers", ["Inverse les gâchettes caméra gauche et droite", "Tauscht die linke und rechte Kamerataste", "Invierte los gatillos de cámara izquierdo y derecho", "Inverte i grilletti della camera sinistro e destro", "Wisselt de linker- en rechtercameraknop"]),
    ("Button pictures in the game's hints", ["Images de boutons dans les conseils du jeu", "Tastenbilder in den Hinweisen des Spiels", "Imágenes de botones en las pistas del juego", "Immagini dei tasti nei suggerimenti del gioco", "Knopafbeeldingen in de tips van het spel"]),
    ("Depth as the original: characters stand on the ground, not in it", ["Profondeur d'origine : les personnages sont sur le sol, pas dedans", "Tiefe wie im Original: Figuren stehen auf dem Boden, nicht darin", "Profundidad original: los personajes pisan el suelo, no lo atraviesan", "Profondità originale: i personaggi stanno sul terreno, non dentro", "Diepte als het origineel: personages staan op de grond, niet erin"]),
    ("Counters as on the PS1: tilted, bright, not squeezed in wide screens", ["Compteurs comme sur PS1 : inclinés, vifs, non écrasés en écran large", "Zähler wie auf der PS1: schräg, hell, nicht gestaucht im Breitbild", "Contadores como en PS1: inclinados, brillantes, sin aplastar en panorámico", "Contatori come su PS1: inclinati, luminosi, non schiacciati in panoramico", "Tellers als op de PS1: schuin, helder, niet geplet op brede schermen"]),
    ("What covers what decided as on the PS1, in its drawing order", ["Ce qui recouvre quoi, décidé comme sur PS1, dans son ordre d'affichage", "Was was verdeckt, wie auf der PS1 in ihrer Zeichenreihenfolge", "Qué tapa a qué, como en PS1, en su orden de dibujo", "Cosa copre cosa, come su PS1, nel suo ordine di disegno", "Wat wat bedekt, zoals op de PS1, in haar tekenvolgorde"]),
    ("Speech from the PS1 at its own quality (needs the US PS1 disc imported)", ["Voix de la PS1 en qualité d'origine (disque PS1 US importé requis)", "Sprache von der PS1 in eigener Qualität (US-PS1-Disc muss importiert sein)", "Voces de PS1 con su calidad (requiere el disco PS1 de EE. UU. importado)", "Voci della PS1 nella loro qualità (serve il disco PS1 USA importato)", "Stemmen van de PS1 in eigen kwaliteit (Amerikaanse PS1-schijf moet geïmporteerd zijn)"]),
    ("Sound effects from your PS1 disc: the cleaner originals (needs the PS1 disc imported)", ["Effets sonores de votre disque PS1 : les originaux plus nets (disque PS1 importé requis)", "Soundeffekte von deiner PS1-Disc: die saubereren Originale (PS1-Disc muss importiert sein)", "Efectos de sonido de tu disco PS1: los originales más limpios (requiere el disco PS1 importado)", "Effetti sonori dal tuo disco PS1: gli originali più puliti (serve il disco PS1 importato)", "Geluidseffecten van je PS1-schijf: de schonere originelen (PS1-schijf moet geïmporteerd zijn)"]),
    ("Yes", ["Oui", "Ja", "Sí", "Sì", "Ja"]),
    ("Game", ["Jeu", "Spiel", "Juego", "Gioco", "Spel"]),
    ("Graphics", ["Graphismes", "Grafik", "Gráficos", "Grafica", "Grafisch"]),
    ("Effects", ["Effets", "Effekte", "Efectos", "Effetti", "Effecten"]),
    // the tabs after the 2026-12-02 rearrangement, and the switch for the technical ones
    // keyboard and mouse (player feedback 2026-12-02)
    ("Mouse camera", ["Caméra souris", "Maus-Kamera", "Cámara con ratón", "Telecamera mouse", "Muiscamera"]),
    ("Mouse speed", ["Vitesse souris", "Maustempo", "Velocidad ratón", "Velocità mouse", "Muissnelheid"]),
    ("Invert mouse", ["Souris inversée", "Maus umkehren", "Invertir ratón", "Inverti mouse", "Muis omkeren"]),
    ("The mouse turns the camera while you play (click into a window first)", ["La souris tourne la caméra en jeu (cliquez d'abord dans la fenêtre)", "Die Maus dreht beim Spielen die Kamera (im Fenster erst hineinklicken)", "El ratón gira la cámara al jugar (en ventana, haz clic primero)", "Il mouse gira la telecamera mentre giochi (in finestra, prima clicca)", "De muis draait de camera tijdens het spelen (in een venster eerst klikken)"]),
    ("How fast the mouse turns the camera", ["Vitesse de rotation de la caméra à la souris", "Wie schnell die Maus die Kamera dreht", "Lo rápido que el ratón gira la cámara", "Quanto velocemente il mouse gira la telecamera", "Hoe snel de muis de camera draait"]),
    ("The mouse turns the camera the other way", ["La souris tourne la caméra dans l'autre sens", "Die Maus dreht die Kamera andersherum", "El ratón gira la cámara al revés", "Il mouse gira la telecamera al contrario", "De muis draait de camera de andere kant op"]),
    ("Menus", ["Menus", "Menüs", "Menús", "Menu", "Menu's"]),
    ("Advanced", ["Avancé", "Erweitert", "Avanzado", "Avanzate", "Geavanceerd"]),
    ("More", ["Plus", "Mehr", "Más", "Altro", "Meer"]),
    ("PSX", ["PSX", "PSX", "PSX", "PSX", "PSX"]),
    ("Show advanced", ["Afficher avancé", "Erweitert zeigen", "Mostrar avanzado", "Mostra avanzate", "Geavanceerd tonen"]),
    ("Shows the Advanced, Fixes and More tabs", ["Affiche les onglets Avancé, Correctifs et Plus", "Zeigt die Reiter Erweitert, Korrekturen und Mehr", "Muestra las pestañas Avanzado, Correcciones y Más", "Mostra le schede Avanzate, Correzioni e Altro", "Toont de tabbladen Geavanceerd, Correcties en Meer"]),
    ("Fixes", ["Correctifs", "Korrekturen", "Correcciones", "Correzioni", "Correcties"]),
    ("Extras", ["Bonus", "Extras", "Extras", "Extra", "Extra's"]),
    ("Controls", ["Commandes", "Steuerung", "Controles", "Comandi", "Besturing"]),
    ("SMAA", ["SMAA", "SMAA", "SMAA", "SMAA", "SMAA"]),
    ("Vsync", ["Vsync", "Vsync", "Vsync", "Vsync", "Vsync"]),
    ("Unlimited", ["Illimité", "Unbegrenzt", "Ilimitado", "Illimitato", "Onbeperkt"]),
    ("Restart the game to apply", ["Redémarrez le jeu pour appliquer", "Zum Anwenden Spiel neu starten", "Reinicia el juego para aplicar", "Riavvia il gioco per applicare", "Herstart het spel om toe te passen"]),
    ("restart", ["redémarrer", "Neustart", "reiniciar", "riavvio", "herstart"]),
    ("Do you really want to quit?", ["Voulez-vous vraiment quitter ?", "Wirklich beenden?", "¿Seguro que quieres salir?", "Vuoi davvero uscire?", "Wil je echt stoppen?"]),
    ("No", ["Non", "Nein", "No", "No", "Nee"]),
    ("PRESS START", ["APPUIE SUR START", "START DRÜCKEN", "PULSA START", "PREMI START", "DRUK OP START"]),   // the title with a controller, worded as the game's own line about the Enter key
    // the title's Settings row (overlay and game letters; playtest 2026-12-02)
    ("Settings", ["Options", "Einstellungen", "Opciones", "Impostazioni", "Instellingen"]),
    ("(game)", ["(jeu)", "(Spiel)", "(juego)", "(gioco)", "(spel)"]),   // the Settings pages' mark after a value that changes gameplay (12.7b item 4)
    ("locked while recording", ["verrouillé", "gesperrt", "bloqueado", "bloccato", "vergrendeld"]),   // a game-affecting row while a recording runs (12.7b item 1)
    ("Select", ["Choisir", "Auswählen", "Elegir", "Seleziona", "Kiezen"]),
    ("Back", ["Retour", "Zurück", "Atrás", "Indietro", "Terug"]),
    ("Return", ["Retour", "Zurück", "Volver", "Indietro", "Terug"]),   // es: the EU game's own word (its Controls screen)   // the Settings pages' last row (as "Back")
    ("Game fixes", ["Corrections du jeu", "Spielkorrekturen", "Correcciones", "Correzioni", "Spelcorrecties"]),   // a Settings submenu
    ("Section", ["Section", "Bereich", "Sección", "Sezione", "Sectie"]),
];

#[cfg(test)]
mod tests {
    /// rc2 step 10 review (Coordinator 2026-12-22): the Settings pages' Return row uses the EU game's own Spanish word (its Controls
    /// screen: "Volver"), and every page title is translated (Dutch "Graphics" was left in English)
    #[test]
    fn return_uses_the_games_spanish_word_and_graphics_is_translated() {
        assert_eq!(super::tr_in(3, "Return"), "Volver");
        for l in 1..=5u8 { assert_ne!(super::tr_in(l, "Graphics"), "Graphics", "language {l}"); }
    }

    use super::*;

    #[test]
    fn every_language_complete() {
        for (k, t) in TABLE {
            for (i, s) in t.iter().enumerate() {
                assert!(!s.is_empty(), "{k}: column {} empty", i + 1);
                assert!(!s.contains('>'), "{k}: '>' is the text markup's escape");
            }
        }
        let mut keys: Vec<&str> = TABLE.iter().map(|(k, _)| *k).collect();
        keys.sort();
        keys.dedup();
        assert_eq!(keys.len(), TABLE.len(), "duplicate keys");
    }

    #[test]
    fn lookups() {
        assert_eq!(tr_in(2, "Continue"), "Fortsetzen");
        assert_eq!(tr_in(0, "Continue"), "Continue");
        assert_eq!(tr_in(9, "Continue"), "Continue");
        assert_eq!(tr_in(1, "not a key"), "not a key");
        assert_eq!(tr_value_in(5, "No. 3"), "Nr. 3");
        assert_eq!(tr_value_in(1, "No. 3"), "N. 3");
        assert_eq!(tr_value_in(2, "1920 x 1080"), "1920 x 1080");
        assert_eq!(tr_value_in(2, "Soft slow"), "Weich langsam");
    }
}
