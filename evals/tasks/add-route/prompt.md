This project serves notes over HTTP. Add `GET /api/find`: it takes `word` in the
query string and answers with JSON

    {"found": [<the notes that have the word>], "count": <how many>}

in the order the notes were added, a note matching if its text contains `word`,
in any case. An empty `word`, or one no note has, gives an empty list and 0.
Start its server and try it before you finish.
