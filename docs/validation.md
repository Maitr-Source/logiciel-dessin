# Validation du dépôt

Le clone standard Windows x64 utilise Rust 1.95.0 et la cible `x86_64-pc-windows-msvc`. Installez les outils Visual Studio avec MSVC x64 et le SDK Windows. Rustup installe Cargo, rustfmt et clippy à partir de `rust-toolchain.toml`. Le manifeste d'egui 0.37.0 exige Rust 1.95. Le projet ne déclare pas de version minimale distincte dans Cargo.toml.

## Mémoire de compilation

Sous Windows, `rustc.exe` compile le code et appelle `link.exe` pour assembler l'exécutable. Les deux processus peuvent donc être présents pendant l'édition de liens. `cargo run` attend la fin de ces étapes avant d'ouvrir la fenêtre. Cargo peut rester visible pendant l'exécution de l'application.

Si une compilation continue alors que l'application est ouverte, cherchez une autre commande Cargo en cours. Un test ou une vérification automatique de l'éditeur peut démarrer alors qu'une instance précédente de l'application tourne encore. Pour identifier la commande, affichez la colonne **Ligne de commande** dans l'onglet **Détails** du Gestionnaire des tâches. Avec rust-analyzer, la vérification à l'enregistrement se règle avec `rust-analyzer.checkOnSave`.

Utilisez `cargo check --locked` pour vérifier une modification sans produire l'exécutable final. Pour essayer l'interface, compilez, attendez la fin de Cargo, puis lancez le fichier directement depuis la racine du dépôt.

```powershell
cargo build --locked --release
if ($LASTEXITCODE -eq 0) { & .\target\release\logiciel-dessin.exe }
```

[.cargo/config.toml](../.cargo/config.toml) limite chaque commande Cargo à deux tâches de compilation parallèles. Exécutez vos commandes Cargo l'une après l'autre. En cas de manque de RAM, utilisez `-j 1` sur la commande Cargo, ou définissez `$env:CARGO_BUILD_JOBS = '1'` dans la session PowerShell avant de lancer le script de tests. Ce réglage réduit le nombre de tâches en concurrence. Un seul processus `rustc` ou `link.exe` peut encore avoir un pic de mémoire.

Les profils de développement et de test conservent les numéros de ligne pour les traces de panique du projet et omettent les symboles des dépendances. Cela réduit le volume de données de débogage à écrire et à traiter par le linker. Pour récupérer l'espace des anciens fichiers, fermez les binaires debug et attendez la fin des compilations. Prévisualisez le nettoyage avec `cargo clean --dry-run --profile dev`, puis exécutez `cargo clean --profile dev` si vous souhaitez supprimer ces artefacts. Le prochain build debug les régénère avec les réglages actuels. Un `cargo clean` sans option supprime aussi les journaux de validation et les autres fichiers stockés sous `target/`.

## Contrôles à consigner

Depuis la racine du dépôt, `powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\scripts\check-windows.ps1` vérifie les commandes et bibliothèques locales. Le diagnostic retourne 1 si un prérequis manque.

Pour les tests, [scripts/test-windows.ps1](../scripts/test-windows.ps1) affiche le bilan et conserve le journal complet dans `target/validation/`. Il accepte `-Offline` quand les dépendances sont déjà en cache.

```powershell
.\scripts\test-windows.ps1 -Mode Cpu
.\scripts\test-windows.ps1 -Mode Gpu -Suite phase4_tests
.\scripts\test-windows.ps1 -Mode All -Suite phase4_tests
.\scripts\test-windows.ps1 -Mode Cpu -Suite project_agd_tests -Filter test_agd_v1_compatibility
```

`Gpu` sélectionne les scénarios ignorés par défaut. `All` inclut aussi les tests CPU. Ces deux modes exigent un rapport d'adaptateur GPU. Choisir `Cpu` pour une suite exclusivement CPU. Le script renvoie un code non nul si Cargo échoue ou si aucun test n'a été exécuté.

Si la session Windows PowerShell bloque les scripts locaux, lancer `powershell.exe -NoProfile -ExecutionPolicy RemoteSigned -File .\scripts\test-windows.ps1 -Mode Gpu -Suite phase4_tests`.
L'option `-ExecutionPolicy RemoteSigned` s'applique au processus lancé. Cette commande utilise Windows PowerShell, inclus avec Windows.

| Contrôle | Commande | Résultat à consigner |
| --- | --- | --- |
| Formatage | `cargo fmt --check` | Code retour |
| Lints | `cargo clippy --locked --all-targets -- -D warnings` | Code retour |
| CPU | `cargo test --locked` | Assertions exécutées et tests GPU ignorés |
| GPU headless | `cargo test --locked -- --ignored --show-output` | Assertions exécutées, backend et adaptateur |
| Release Windows | `cargo build --locked --release` | Code retour et cible |
| Verrou | `git diff --exit-code -- Cargo.lock` | Verrou inchangé |

Relevez `git rev-parse HEAD`, les éventuels changements locaux, `rustc -Vv`, la version de Windows et l'adaptateur annoncé par le test GPU. La suite GPU essaie un adaptateur standard, puis un adaptateur de secours. Un runner dédié doit disposer d'un pilote matériel ou logiciel capable de créer un périphérique wgpu. Le job GPU publie une erreur d'initialisation si cette condition manque.

## Fenêtre Windows sur un profil jetable

Ce bloc est compatible avec Windows PowerShell 5.1 et PowerShell 7. Il copie le binaire release dans un répertoire temporaire. Le processus utilise un APPDATA privé et écrit son journal à côté du binaire copié.

```powershell
$profilRecette = New-Item -ItemType Directory -Path (
    Join-Path ([IO.Path]::GetTempPath()) ("dessin-recette-" + [guid]::NewGuid())
)
$binRecette = Join-Path $profilRecette.FullName logiciel-dessin.exe
Copy-Item target/release/logiciel-dessin.exe $binRecette
$lancementRecette = [Diagnostics.ProcessStartInfo]::new($binRecette)
$lancementRecette.WorkingDirectory = $profilRecette.FullName
$lancementRecette.UseShellExecute = $false
$lancementRecette.EnvironmentVariables["APPDATA"] = $profilRecette.FullName
$fenetreRecette = [Diagnostics.Process]::Start($lancementRecette)
```

Ouvrez et enregistrez les dessins d'essai dans ce répertoire. Déplacez un panneau de gauche à droite, redimensionnez-le puis redémarrez avec le même profil pour vérifier sa disposition. Consignez la version du pilote, le backend et la mise à l'échelle. Fermez l'application avant de retirer le répertoire temporaire.

Pour mesurer la mémoire de l'application au repos, lancez le binaire directement avec un profil neuf une fois Cargo terminé. Laissez la toile vierge 30 secondes, puis relevez la mémoire résidente privée et la mémoire GPU dédiée et partagée de `logiciel-dessin.exe` dans le Gestionnaire des tâches. Consignez aussi le profil Cargo et l'adaptateur utilisé.

## Parcours hors ligne optionnel

Depuis un clone connecté au même SHA, avec la chaîne Rust déjà installée, exécutez `cargo vendor --locked vendor`. Ajoutez les sections `[source.*]` imprimées par Cargo au `.cargo/config.toml` existant pour ce clone, en conservant les réglages de compilation. Cette redirection est propre au bundle hors ligne. Transférez ensemble le verrou, la configuration fusionnée et le dossier `vendor/`. Sur le poste isolé, utilisez `cargo test --frozen` et `cargo build --frozen --release`. Ce parcours demande un bundle produit pour le verrou du clone.

## Premier relevé du 30 novembre 2026

Le clone de validation est détaché sur `56262ae426840dc2a04bfd3535bb0d6f50748b25`. Les changements de l'étape 1 y ont été copiés pour les contrôles. Le verrou est identique au SHA d'audit. Son SHA-256 est `871031447d355d5d08d1eccba8925a9f6f724641a0de631cd77ec437058f3439`.

| Contrôle | Environnement | Résultat |
| --- | --- | --- |
| `cargo fmt --check` | Ubuntu 24.04 dans WSL2, Rust 1.95.0 `59807616e` | Réussi sur le clone. |
| Tests AGD CPU | Même environnement, harnais temporaire avec flate2 1.1.11 et les versions de compression du verrou | 37 réussis, dont la lecture v1, le round trip v2 avec masques et les récents. |
| Test de typographie | Même environnement, test compilé directement avec rustc | 1 réussi sur le clone. |
| Clippy, tests CPU/GPU et build release avec le verrou complet | Même environnement | Vérifications arrêtées avant la compilation. La résolution en ligne dépasse les délais d'accès à crates.io. Le cache local des entrées d'index et des archives du verrou reste incomplet malgré les relances. |
| Compilation et fenêtre natives | Windows x64, build 26300 | Le compilateur MSVC et le SDK Windows n'étaient pas installés. La préparation d'une chaîne locale portable n'a pas fourni un binaire exécutable. La recette de fenêtre reste à exécuter. |

Les 63 scénarios GPU sont déclarés ignorés par défaut et sélectionnés par la commande GPU. Aucun résultat GPU n'a été observé pendant ce relevé. Le scénario d'ancrage vérifie aussi la disposition enregistrée dans son profil jetable quand il s'exécute.

## Reprise des contrôles

Les archives de crates.io et les entrées d'index manquantes ont été récupérées et comparées aux sommes du verrou. Les contrôles suivants utilisent le même clone et Rust 1.95.0 sous WSL2, avec le registre mis en cache.

| Contrôle | Résultat |
| --- | --- |
| `cargo clippy --locked --all-targets -- -D warnings` | Réussi. |
| `cargo test --locked` | Réussi, 236 tests CPU et 63 scénarios GPU ignorés. |
| `cargo test --locked -- --ignored --show-output --test-threads=1` | 63 tests réussis sur llvmpipe, Vulkan, LLVM 20.1.2. Le test d'ancrage a relu le layout du profil jetable. |
| `cargo check --locked --all-targets --target x86_64-pc-windows-msvc` | Réussi en compilation croisée depuis WSL2. |
| `cargo build --locked --release` | Réussi pour la cible Linux de WSL2. |
| Profil habituel sous WSL | La comparaison des listes de fichiers et de leurs empreintes SHA-256 avant et après une seconde exécution GPU ne relève aucun changement dans les répertoires de persistance par défaut. |

La compilation croisée release pour Windows x64 a ensuite réussi avec Rust 1.95.0 et les bibliothèques MSVC et SDK. La ressource `app.res` a été passée à l'éditeur de liens.

### Recette en fenêtre Windows

Le binaire croisé a été lancé deux fois sous Windows x64, build 26300, avec un APPDATA et un répertoire de travail jetables. La fermeture du panneau Pinceau a écrit `layout.txt` en version 2. Après redémarrage, le panneau est resté fermé. La sauvegarde d'un projet vierge de 1920 x 1080 a produit `projet.agd`. Le projet a été rouvert depuis les récents après redémarrage. Le journal indique deux arrêts normaux.

Les gestes automatisés de déplacement du panneau Couleur et de redimensionnement des séparateurs n'ont produit aucun changement visible ou persistant. Les tests headless exercent ces gestes synthétiques avec succès. La reproduction par geste manuel sur la fenêtre relève de la recette détaillée de l'étape 4.

### Contrôles natifs sous Windows

Le même clone a été contrôlé sous Windows x64, build 26300, avec Rust 1.95.0 (`59807616e`, hôte `x86_64-pc-windows-msvc`), MSVC 14.52.37025 et SDK Windows 10.0.26100.0.

| Contrôle | Résultat |
| --- | --- |
| `cargo fmt --check` | Réussi. |
| `cargo clippy --locked --all-targets -- -D warnings` | Réussi. |
| `cargo test --locked` | 236 tests CPU réussis. Les 63 scénarios GPU ont été laissés à la suite dédiée. |
| `cargo test --locked -- --ignored --show-output --test-threads=1` | 63 tests réussis sur Intel RaptorLake-S Mobile Graphics Controller, Vulkan, GPU intégré. |
| `cargo build --locked --release` | Réussi. Le binaire `target/release/logiciel-dessin.exe` a été produit par la chaîne Windows x64 native. |
| `git diff --exit-code HEAD -- Cargo.lock` | Code 0. L'empreinte du verrou du clone correspond au SHA-256 indiqué dans le premier relevé. |
| Profil habituel | La comparaison des fichiers et des empreintes SHA-256 avant et après les deux suites n'a relevé aucun changement. |

## Identité et persistance des dessins

Une révision suit les actions qui modifient les données AGD. Elle couvre les dimensions, l'ordre et les propriétés persistées des calques, leurs pixels et leurs masques. L'annulation et le rétablissement retrouvent les révisions associées. Une nouvelle action persistée reçoit une révision unique, même lorsque l'historique a atteint sa limite. La création et le remplacement complet d'un masque sont également annulables. Le calque actif, la sélection et le verrou alpha sont des états d'édition.

L'autosauvegarde d'un projet nommé vit dans `.agd-autosaves/<nom du projet>/recovery.agd`, dans le dossier du projet. Chaque brouillon a sa propre destination dans `.agd-drafts` dans le profil. Le démarrage propose la plus récente des sauvegardes valides des projets récents et des brouillons. Un fichier partagé hérité `.autosave.agd` peut être récupéré comme brouillon. L'utilisateur choisit sa destination à l'enregistrement.

Le projet et le layout partagent une écriture par fichier temporaire exclusif dans le dossier cible. Le temporaire est fermé après synchronisation, puis renommé par-dessus la cible. Un échec laisse la cible précédente accessible et le nettoyage du temporaire est tenté. Un arrêt du processus avant le renommage laisse l'ancienne cible en place et peut laisser un temporaire `.tmp`. Après le renommage, la cible désigne la nouvelle version complète. Le layout se charge toujours avec sa politique de repli vers la disposition par défaut. Les versions AGD et layout sont inchangées.


La suite ciblée `cargo test --locked --test phase4_tests -- --include-ignored --test-threads=1` a réussi ses 13 tests sous Windows x64, dont 8 scénarios GPU sur Intel RaptorLake-S avec Vulkan. Elle vérifie notamment les pixels des sauvegardes voisines, l'annulation d'Enregistrer sous, la récupération après un échec de lecture, le changement de document pendant une lecture GPU, le retour à la révision enregistrée et la conservation de l'AGD et du layout quand Windows refuse le remplacement.

La suite complète `cargo test --locked --offline -- --include-ignored --test-threads=1` a exécuté 305 tests avec succès sous Windows x64, y compris les scénarios GPU et la lecture AGD v1/v2. `cargo fmt --check` et `cargo clippy --locked --offline --all-targets -- -D warnings` ont réussi.

## Historique et fusion

Fusionner vers le bas compose une paire de calques adjacents sur fond transparent et reporte le résultat dans un calque Normal, à 100 %, sans masque ni écrêtage. Les deux calques peuvent employer des opacités et des masques distincts. L'écrêtage du calque supérieur par le calque inférieur de la paire est pris en compte. Deux calques Normal peuvent être fusionnés sur un fond coloré. Un mode comme Multiply est accepté quand les calques situés sous la paire sont tous masqués.

L'application refuse la fusion si un calque visible de la paire utilise un mode différent de Normal et qu'un calque visible subsiste dessous. Ce contrôle conservateur se fonde sur la visibilité, y compris si un calque visible contient uniquement des pixels transparents. Elle refuse également la fusion si le calque inférieur visible est écrêté par un calque extérieur ou si le voisin du dessus est écrêté. Dans ce dernier cas, l'écrêtage lit l'alpha brut du calque supérieur de la paire et recevrait celui de la fusion après l'opération. Le refus conserve le document et son historique. L'aplatissement, lui, capture le composite de toute la pile.

Les tests comparent les canaux RGBA8 prémultipliés, avec un écart maximal de 2 niveaux sur 255 par canal pour les cas de fusion vérifiés. Les passes successives quantifient en RGBA8 et le regroupement peut modifier l'arrondi. Les tests de refus vérifient que le pixel échantillonné reste strictement identique.

L'historique garde au plus 100 actions et vise 512 Mio de données retenues par pile. Le calcul inclut l'action entrante et utilise les dimensions réelles des snapshots. Une fusion compte trois textures RGBA8 ainsi que les copies CPU des masques. Un aplatissement comptabilise chaque texture de calque conservée et les masques CPU et GPU. Le calcul ne mesure pas les allocations internes du pilote. Si la dernière action dépasse seule le budget, elle reste seule dans sa pile pour permettre son annulation ou son rétablissement. Une nouvelle édition abandonne la pile de rétablissement.

```powershell
.\scripts\test-windows.ps1 -Mode All -Suite merge_fidelity_tests
```

Sur Windows x64, avec Rust 1.95.0 et le worktree basé sur `56262ae`, le script en mode `All -Offline` a exécuté 308 tests avec succès. Les 4 scénarios de `merge_fidelity_tests` ont tourné sur l'Intel RaptorLake-S Mobile Graphics Controller (Vulkan). `cargo fmt --check` et `cargo clippy --locked --offline --all-targets -- -D warnings` ont réussi.

## Étape 4 en fenêtre Windows et autosauvegarde

Relevé réalisé le 30 novembre 2026 à partir de `56262ae426840dc2a04bfd3535bb0d6f50748b25` avec les changements locaux des étapes 1 à 4. Windows x64, build 26300, Rust 1.95.0 et SDK 10.0.26100.0. Les essais de fenêtre utilisent un profil APPDATA jetable.

### Cadence et coût de l'autosauvegarde

La boucle winit attend l'échéance de deux secondes quand un document modifié est au repos. Une fois la collecte lancée, elle réveille les trames au besoin, avec une cible de sondage de 16 ms. Après publication et tant qu'aucune révision ne change, l'autosauvegarde cesse de demander des trames. La compression, l'écriture et la synchronisation du fichier temporaire se font sur un fil de travail. La trame publie le résultat par renommage après validation de la révision et de la destination. Si la session change, le fichier temporaire est écarté et la sauvegarde précédente reste utilisable.

Mesures sur le profil Cargo release, sous Windows. Projet de 2 048 x 2 048 px, quatre calques RGBA8 remplis par un générateur xorshift32 déterministe (graine 0x12345678, décalages 13, 17 et 5, octet faible à chaque itération), 64 Mio bruts, fichier AGD de 67 119 596 octets. Trois essais par mode sur le même poste. Le chronomètre commence après la lecture GPU. Chaque résultat asynchrone a été relu et comparé au projet d'origine.

| Mesure | Min. | Max. |
| --- | ---: | ---: |
| Compression, écriture et publication synchrones via `save_to_path` | 1 651,73 ms | 1 698,17 ms |
| Temps écoulé jusqu'à la publication asynchrone, avec sondage toutes les 16 ms | 1 620,70 ms | 1 674,53 ms |
| Plus long appel du fil de la fenêtre lors de la phase d'écriture dans chacun des trois essais | 1,54 ms | 7,86 ms |

La mesure synchrone reproduit l'appel de l'ancien chemin d'écriture. La dernière ligne chronomètre `tick_autosave` pendant la phase d'écriture, publication comprise. Elle n'inclut ni la lecture GPU des calques ni le reste du rendu de la trame.

### Résultats en fenêtre

| Exécution | Résultat observé |
| --- | --- |
| Premier binaire release de l'étape 4, profil neuf avec `layout.txt` v1 | Layout lu au démarrage, avec Pinceau en bas et Réglages à gauche. L'icône de la barre de titre est visible. Tab masque les panneaux et les réaffiche. Un point tracé sur la toile masquée a déclenché la création d'un brouillon AGD sans autre interaction. |
| Diagnostic des gestes en release | Le glisser rapide du titre et le routage d'un clic vers le canevas avec les panneaux affichés ont reproduit deux défauts. egui ne signale pas de glisser quand pression et relâchement arrivent dans la même trame. La zone libre estimée par egui ne correspond pas au rectangle de la toile calculé par l'application. |
| Binaire de diagnostic avec les corrections de routage, Windows à 150 % | Couleur déplacé de gauche à droite par un glisser rapide, inséré avant Calques. Le séparateur gauche a suivi le pointeur. Le fichier v2 contient les deux changements. Le journal relève une NVIDIA GeForce RTX 4070 Laptop GPU, Vulkan, pilote NVIDIA 610.91. |

La recette interactive a été interrompue avec Échap avant la reprise complète sur le nouveau binaire release. Restent à rejouer le tracé avec les panneaux affichés, les dépôts vers la gauche, le bas, le flottant et entre deux panneaux, les séparateurs droit et bas, la poignée flottante, les clics et molettes du contenu, la fermeture et la réouverture, la réinitialisation et le redémarrage avec lecture du v2 produit. Vérifier aussi un changement de mise à l'échelle, une fenêtre plus étroite, une perte de focus pendant un geste, F3, Ctrl + molette, la symétrie des formes avec Maj et Alt et l'icône de la barre des tâches.

La reprise a confirmé la compilation du binaire final avec `cargo build --locked --offline --release --bin logiciel-dessin` et son démarrage sur un nouveau profil jetable. La fenêtre affiche la disposition v1 attendue et l'icône de titre. Le journal du binaire final confirme la RTX 4070 Laptop, Vulkan, le pilote 610.91 et l'échelle de 150 %. La capture fonctionne, mais l'outil d'interaction retourne `failed to activate captured window` à l'activation comme au clic. Ce démarrage couvre la lecture du profil, sans permettre de valider les gestes restants.

La dernière suite complète a exécuté 310 tests sans échec, avec l'Intel RaptorLake-S Mobile Graphics Controller sous Vulkan pour les scénarios headless. Le contrôle `cargo fmt --check` est passé et le verrou Cargo est inchangé.

Une nouvelle session interactive a permis de tracer avec les panneaux affichés sur le binaire release, de masquer le HUD avec F3, de passer d'une fenêtre de 856 points à une fenêtre maximisée de 1 707 points, de sélectionner Crayon graphite dans le panneau Pinceau et de tracer avec le mode Radial 4. La fermeture de Pinceau par son bouton X et sa réouverture depuis Affichage ont fonctionné. Le profil a été réécrit en v2. Le glisser du titre et le séparateur droit ont encore échoué dans ce binaire. Les événements de glisser des titres et des poignées suivent désormais l'appui initial d'une trame à l'autre. Le panneau Pinceau possède une zone de défilement pour donner accès aux réglages qui dépassent du cadre.

Avec les corrections suivantes, les 311 tests CPU et GPU passent, dont un scénario qui sépare la trame d'appui et de mouvement de celle du relâchement. Clippy passe avec `-D warnings`. En fenêtre de diagnostic sur le même GPU à 150 %, le profil v2 du premier lancement a été relu. Les dépôts à droite, au centre en flottant, en bas et à gauche ont réussi, ainsi que l'insertion de Pinceau entre Couleur et Réglages, les trois séparateurs, la poignée flottante et le défilement dans Pinceau. Les changements de position, d'ordre et de dimensions sont écrits dans le profil v2. Ces gestes restent à confirmer sur le binaire release intégrant les mêmes corrections.

La compilation release corrigée a confirmé le redémarrage avec l'ordre v2 Couleur, Pinceau, Réglages, puis les dépôts à droite, au centre, en bas et à gauche, avec insertion entre Pinceau et Réglages. Les trois séparateurs, la poignée flottante, le défilement dans Pinceau, Tab et F3, le zoom à la molette, l'ouverture et la fermeture du menu rapide de pinceau ainsi que la réinitialisation de la disposition ont aussi été observés dans cette fenêtre. Le journal relève toujours Vulkan, la RTX 4070 Laptop, le pilote 610.91 et l'échelle Windows de 150 %.

### Contrôles manuels et résultat de la recette

| Contrôle | Résultat rapporté par l'utilisateur |
| --- | --- |
| Ctrl + molette | Déplacement confirmé dans les deux directions. |
| Symétrie avec Maj et Alt | La symétrie semble fonctionner, mais les rectangles apparaissent sous forme de traits. Le rendu est à corriger à l'étape 4.5 du [plan](../PLAN.md#45-corriger-le-rendu-des-rectangles-avec-symétrie). |
| Perte de focus pendant un glisser | Contrôle réussi. |
| Changement d'échelle Windows en cours de session | Contrôle réussi. La valeur de départ mesurée en fenêtre est de 150 %. La valeur testée manuellement n'a pas été précisée. |
| Icône de la barre des tâches | Correspondance avec l'icône de la barre de titre confirmée. |

La recette de l'étape 4 est terminée. Elle a mis en évidence le défaut de rendu suivi à l'étape 4.5.

## Étape 4.5 : Rectangles en symétrie radiale

Sur la copie release avant correction (arbre de travail basé sur `56262ae`), la recette sur profil jetable reproduit les traits verticaux en mode Radial 4, en contour et en plein sans modificateurs. L'utilisateur a aussi reproduit les traits en maintenant Maj + Alt. Le journal de la fenêtre relève Vulkan, une NVIDIA GeForce RTX 4070 Laptop GPU, le pilote 610.91 et une mise à l'échelle de 125 %.

Le moteur conserve désormais l'étirement horizontal des segments rasterisés et calcule la zone à fusionner à partir de leur étendue après étirement. La régression `radial4_rectangle_drag_preserves_filled_and_outlined_squares` rejoue le clic-glisser et compare le calque pixel par pixel en plein et en contour, avec et sans Maj + Alt. Elle vérifie les quatre positions obtenues par quarts de tour autour du centre de la toile et, avec Maj + Alt, les carrés centrés sur le point d'appui et ses copies.

`cargo check --locked` et `scripts/test-windows.ps1 -Mode All` sont passés. La suite complète compte 312 tests réussis, avec l'Intel RaptorLake-S Mobile Graphics Controller sous Vulkan pour les tests GPU headless.

Après `cargo build --locked --release`, les mêmes glissés sans modificateurs produisent quatre contours fermés et quatre rectangles pleins dans la fenêtre corrigée. Le journal relève le même GPU, le même pilote et la même mise à l'échelle.

L'utilisateur a confirmé le tracé avec Maj + Alt dans la fenêtre corrigée. La toile de recette montre des carrés pleins et des contours carrés fermés.

## Étape 5 : documentation et livraisons

Relevé du 30 novembre 2026 sur l'arbre de travail basé sur `56262ae426840dc2a04bfd3535bb0d6f50748b25`, avec les changements des étapes 1 à 5. Windows x64, build 26300, Rust 1.95.0 (`59807616e`), MSVC x64 et SDK 10.0.26100.0.

### Changements vérifiés

- Les consignes de `AGENTS.temp.md` ont été comparées aux modules en place, puis intégrées à [AGENTS.md](../AGENTS.md). Le brouillon est supprimé. La passation `instruction.txt` est archivée dans [docs/archives](archives/passation-2026-11-27.txt), avec sa correspondance dans [historique.md](historique.md).
- Le code de la bibliothèque importe les chemins réels des modules. Les réexports historiques de [src/lib.rs](../src/lib.rs) restent pour les tests et le benchmark. Le réexport `dock`, sans usage hors du crate, est retiré. Les écarts restants sont listés dans [architecture.md](architecture.md#état-après-la-migration).
- La version applicative passe de `0.1.0` à `2.1.0-dev`, selon les règles de [livraison.md](livraison.md). Seule l'entrée `logiciel-dessin` de `Cargo.lock` change. Le changelog a une rubrique `Non publié` et des sections 2.0.1 et 2.0.2 reliées à leurs commits.
- Le job Windows de la CI publie le binaire, son empreinte et `build-info.txt`. Il refuse un tag `v*` différent de la version du manifeste. Le journal du binaire indique la version et le commit au démarrage.
- Le journal se replie sur le profil si le dossier de l'exécutable refuse l'écriture.
- Le titre de l'étape 4.5 contenait un tiret cadratin refusé par `text_sanity_tests`. Il est remplacé par un deux-points, sans changer l'ancre.

### Résultats

| Contrôle | Résultat |
| --- | --- |
| `cargo fmt --check` | Réussi. |
| `cargo clippy --locked --all-targets -- -D warnings` | Réussi. |
| `scripts/test-windows.ps1 -Mode All` | 315 tests réussis, 0 échec, 0 ignoré. GPU headless : Intel RaptorLake-S Mobile Graphics Controller, Vulkan. Les 3 nouveaux tests couvrent le repli du journal, l'ordre des emplacements et l'identité de compilation. |
| `cargo build --locked --release` | Réussi. `git diff -- Cargo.lock` ne montre que la ligne de version du paquet. |
| `cargo metadata --locked --no-deps` | Version `2.1.0-dev`, lue comme dans l'étape de contrôle des tags de la CI. |
| Blocs PowerShell de la CI | Analysés sans erreur de syntaxe. L'étape d'empaquetage, exécutée localement sur le binaire release, produit l'exécutable, `LICENSE`, `LISEZMOI.txt`, `SHA256SUMS.txt` et `build-info.txt`. Le premier passage sur GitHub Actions reste à observer. |
| `GITHUB_SHA` | Un build debug avec une valeur d'essai contient ce SHA. Un nouveau build sans la variable ne le contient plus. |
| Ressource d'icône | `rc.exe /nologo /fo <fichier> app.rc` du SDK 10.0.26100.0 reproduit l'`app.res` versionné, avec la même empreinte SHA-256. |
| Liens de la documentation | Les liens relatifs et ancres des fichiers Markdown de la racine et de `docs/` pointent vers des fichiers et titres existants. Les références d'audit de PLAN.md renvoient au commit `56262ae` sur GitHub. |

### Journal en lecture seule

Le binaire release a été copié dans un dossier temporaire dont l'ACL refuse l'écriture à l'utilisateur courant. Une sonde d'écriture a été refusée. Le binaire a été lancé avec un APPDATA jetable, puis fermé par sa fenêtre. Aucun fichier n'a été créé à côté de l'exécutable. Le journal a été créé dans `<APPDATA>\logiciel-dessin\atelier-dessin.log` avec le démarrage, `version 2.1.0-dev commit local`, la RTX 4070 Laptop sous Vulkan avec le pilote 610.91, l'échelle de 150 % et l'arrêt normal. Après retrait de l'interdiction, un second lancement a écrit le journal à côté de l'exécutable et rien dans le nouveau profil. Le dossier temporaire a été supprimé.

### Découverte des consignes

Une session Claude Code non interactive, lancée dans le dépôt sans outil de lecture, a cité `docs/livraison.md` et `cargo check --locked`, qui ne figurent que dans le nouvel `AGENTS.md`. La découverte par Codex n'a pas été vérifiée dans ce relevé.

### Contrôles restants

- Observer la première exécution de la CI modifiée et le téléchargement de l'artefact.
- Vérifier la découverte d'`AGENTS.md` dans une session Codex.
- Choisir le numéro de la prochaine livraison, puis suivre la procédure de [livraison.md](livraison.md#livrer-une-version).

## Refonte UI Atelier

Relevé du 23 décembre 2026 sous Windows x64 avec Rust 1.95.0, sur une AMD Radeon RX 7600 sous Vulkan. L'interface adopte le thème sombre " Atelier " inspiré de macOS : palette graphite et accent bleu `#0A84FF`, barre supérieure unifiée de 36 px, HUD compact avec popover de performance et notifications toast, panneaux en cartes arrondies et poignées de redimensionnement discrètes. Le Dock d'outils flottant s'attache aux quatre bords de la zone de toile (haut, bas, gauche, droite) via sa poignée : bande lumineuse sur le bord visé pendant le glisser, aimantation élastique avec lueur d'accrochage, bord mémorisé par la clé `tool_dock=` de `layout.txt` et bande de 96 px réservée du côté actif. Au survol, la silhouette de la barre se déforme réellement : une **bosse unique** (enveloppe lisse de cercles tangents à la capsule, façon métaballe) suit le pointeur le long du grand axe et s'estompe quand la souris la quitte, sans ovale rapporté ni cadre carré autour des icônes. Les panneaux attachés (gauche, droite, bas) reposent sur une carte de zone arrondie. Le HUD de statut (outil, coordonnées ou dimensions, zoom, pression, masque) est intégré en pied du panneau Réglages et ne flotte plus sur la toile ; le panneau Pinceau flottant reste ouvert par défaut. La loupe pipette (Alt) est centrée sur le curseur : le pixel sous le pointeur est la cellule centrale encadrée. La disposition par défaut place Couleur et Réglages à gauche (largeur 264 px, poids 0,55 et 0,45), Calques à droite (largeur 272 px) et Pinceau flottant (372 x 500 px). `layout.txt` reste au format `version=2`, la lecture de la version 1 est conservée et un ancien fichier sans clé `tool_dock` place le Dock en bas.

| Contrôle | Résultat |
| --- | --- |
| `cargo fmt --check` | Réussi. |
| `cargo clippy --locked --all-targets -- -D warnings` | Réussi. |
| `.\scripts\test-windows.ps1 -Mode Cpu` | 254 tests réussis, 0 échec, 73 ignorés. |
| `.\scripts\test-windows.ps1 -Mode Gpu` | 73 tests réussis, 0 échec (AMD Radeon RX 7600, Vulkan, DiscreteGpu). |
| `.\scripts\test-windows.ps1 -Mode All` | 327 tests réussis, 0 échec, 0 ignoré (254 CPU + 73 GPU headless). |
| `cargo build --locked --release` | Réussi ; binaire release reconstruit et copié dans le dossier `release` du poste. |
| `git diff --exit-code -- Cargo.lock` | Code 0, verrou inchangé. |

Neuf tests unitaires dans `tool_dock.rs` couvrent la géométrie du Dock, l'effet de loupe, la convergence de l'animation, la glissade et l'extinction de la bosse unique, sa forme de dôme sur chaque type de bord, l'absence de débordement aux extrémités du widget (le rayon des cercles est borné par la place restante jusqu'au bout le plus proche), le placement du Dock sur chaque bord, le choix du bord le plus proche et la courbe d'aimantation. `tests/ui_integration_tests.rs` vérifie qu'un clic sur le Dock choisit l'outil sans tracer sur la toile, que la bande de 96 px reste libre et que glisser la poignée vers le haut attache le Dock en haut, réserve la bande correspondante et écrit `tool_dock=Top` dans `layout.txt`. `tests/ui_layout_tests.rs` couvre la sérialisation des quatre bords et le repli sur le bas pour un ancien fichier ou une valeur inconnue. Les tests `ui_layout_tests` et `ui_integration_tests` ont été alignés sur les nouvelles largeurs par défaut, la taille flottante du Pinceau et l'absence d'encoche latérale.

La recette visuelle a été faite hors écran avec `examples/ui_capture.rs` (rendu egui_wgpu et `ViewportRenderer` identiques à la fenêtre) sur les scénarios `default`, `select`, `perf`, `popup`, `welcome`, `plain`, `loupe`, `dock_top`, `dock_left`, `dock_right` et `dock_end` (survol de la dernière icône, sans débordement) : captures dans `target/ui_preview_*.png`, sans débordement des panneaux, du HUD ou des infobulles, avec la bosse unique de la barre et le pied de statut visibles. La recette en fenêtre réelle (glisser de la poignée du Dock a la souris, aimantation, redémarrage avec `layout.txt`, loupe Alt) reste à rejouer sur un profil jetable.
