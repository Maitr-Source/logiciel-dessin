# Versions et livraisons

Règles de version, de notes de livraison et de distribution du binaire Windows. Les contrôles à exécuter avant une livraison sont décrits dans [validation.md](validation.md).

## Version applicative

La version de l'application est celle de [Cargo.toml](../Cargo.toml). Elle suit le schéma `MAJEUR.MINEUR.CORRECTIF`. Entre deux livraisons, la branche principale porte le suffixe `-dev` de la prochaine version prévue. Le numéro final est confirmé au moment de la livraison.

L'historique vérifiable du dépôt ne contient aucun tag. Deux commits portent un numéro de version dans leur titre, `816ac72` pour 2.0.1 et `655ece4` pour 2.0.2. Le manifeste indiquait alors `0.1.0`. La série 2.0 est retenue comme référence et la version de travail est `2.1.0-dev`, car les changements non publiés ajoutent des fonctionnalités, comme les sauvegardes de secours par projet et la règle de fusion.

Les formats de fichiers gardent leur propre numérotation : AGD v2 sous la signature `AGD1`, `layout.txt` en `version=2` et `shortcuts.txt` sans version. Une nouvelle version de l'application ne change pas ces numéros.

Un changement de version modifie aussi l'entrée `logiciel-dessin` de `Cargo.lock`. Les versions des dépendances restent inchangées. Après modification de `Cargo.toml`, `cargo check --locked` signale un verrou à mettre à jour tant que cette entrée diffère.

## Notes de livraison

[CHANGELOG.md](../CHANGELOG.md) suit le principe de [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/). La rubrique `Non publié` reçoit les changements visibles pour l'utilisateur et les changements de compatibilité. À la livraison, elle devient une section `[X.Y.Z] - AAAA-MM-JJ` avec le tag et le SHA. Les catégories sont Ajouté, Modifié, Corrigé et Retiré. Les décisions techniques et les relevés de tests restent dans la documentation du projet.

## Livrer une version

1. Retirer le suffixe `-dev` dans `Cargo.toml` et `Cargo.lock`, puis renommer la rubrique `Non publié` du changelog avec la version et la date.
2. Exécuter les contrôles de [validation.md](validation.md#contrôles-à-consigner) et la recette en fenêtre, puis committer.
3. Créer et pousser le tag `vX.Y.Z` sur ce commit. La CI refuse un tag dont le nom diffère de `v` suivi de la version de `Cargo.toml`.
4. Récupérer l'artefact `logiciel-dessin-<version>-<sha>` du job Windows. Il contient `logiciel-dessin.exe`, `LICENSE`, `LISEZMOI.txt`, `SHA256SUMS.txt` et `build-info.txt`. Ce dernier indique la version, le SHA, la référence Git, l'exécution de CI, la version de rustc et la cible.
5. Reporter dans la section du changelog le tag, le SHA et l'empreinte SHA-256 du binaire publié.

Chaque push produit le même artefact. Un binaire d'une branche se relie donc à son commit, même sans tag. La CI conserve les artefacts selon la durée de rétention du dépôt GitHub. Un binaire destiné à durer doit être joint à une publication GitHub.

Le binaire écrit sa version et son commit sur la première ligne de son journal, par exemple `INFO demarrage version 2.1.0 commit <sha>`. Le SHA vient de la variable `GITHUB_SHA` lue par [build.rs](../build.rs). Une compilation locale indique `commit local`.

## Ressource d'icône Windows

[app.rc](../app.rc) déclare [app.ico](../app.ico) comme icône de l'exécutable. Le fichier compilé `app.res` est versionné. Sur un hôte Windows, [build.rs](../build.rs) le passe à l'éditeur de liens s'il existe. Sans lui, l'exécutable n'a pas d'icône dans l'Explorateur, tandis que la fenêtre et la barre des tâches gardent le logo appliqué par winit.

Après modification de l'icône, régénérer la ressource avec le compilateur de ressources du SDK Windows, depuis la racine du dépôt.

```powershell
& "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.0.26100.0\x64\rc.exe" /nologo /fo app.res app.rc
```

Adapter le numéro du SDK au poste. Depuis une invite développeur Visual Studio, `rc /nologo /fo app.res app.rc` suffit. Le 30 novembre 2026, cette commande a reproduit à l'octet près le `app.res` versionné, avec le SDK 10.0.26100.0.

## Données de l'application

Sous Windows, le profil est `%APPDATA%\logiciel-dessin`. Ailleurs, le layout et les récents utilisent `$HOME/.config/logiciel-dessin` et les raccourcis `$HOME/.logiciel-dessin`.

| Donnée | Emplacement |
| --- | --- |
| Disposition des panneaux | `layout.txt` dans le profil |
| Raccourcis | `shortcuts.txt` dans le profil |
| Projets récents | `recents.txt` dans le profil |
| Sauvegardes de secours des brouillons | `.agd-drafts\` dans le profil |
| Ancienne sauvegarde partagée | `.autosave.agd` dans le profil, lue comme brouillon |
| Sauvegarde de secours d'un projet nommé | `.agd-autosaves\<nom du projet>\recovery.agd` à côté du projet |
| Journal | `atelier-dessin.log` à côté de l'exécutable, sinon dans le profil |

Le journal essaie d'abord le dossier de l'exécutable. Si ce dossier refuse l'écriture, par exemple dans `Program Files` ou un partage en lecture seule, il est créé dans le profil. Si aucun emplacement n'est accessible, l'application fonctionne sans journal. Les tests et la recette fournissent un profil jetable, décrit dans [validation.md](validation.md#fenêtre-windows-sur-un-profil-jetable).
