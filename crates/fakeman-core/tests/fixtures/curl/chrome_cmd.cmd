curl ^"https://api.example.com/v1/users?team=7^&sort=name^" ^
  -H ^"accept: application/json, text/plain, */*^" ^
  -H ^"content-type: application/json^" ^
  -b ^"session=abc123; theme=dark^" ^
  -H ^"sec-ch-ua: ^\^"Chromium^\^";v=^\^"131^\^", ^\^"Not_A Brand^\^";v=^\^"24^\^"^" ^
  -H ^"user-agent: Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36^" ^
  --data-raw ^"^{^\^"firstname^\^":^\^"Lena^\^",^\^"age^\^":31,^\^"note^\^":^\^"50^% off ^&^& 100^%^25 more^\^",^\^"path^\^":^\^"C:^\^\^\^\temp^\^",^\^"quote^\^":^\^"say ^\^\^\^"hi^\^\^\^"^\^"^}^"