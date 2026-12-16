# 0005 `-` means standard input

Bodies and appended text are read from standard input only when the argument is `-`. Reading
stdin automatically would hang when Claude's Bash tool leaves it open.
