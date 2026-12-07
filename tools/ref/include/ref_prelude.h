/* Force-included before every original source file.  The original targets
   Win32, where `long` is 32 bits (BIANGLE, BIPOINTS, the 32-bit span stores
   in iwcpolyg.c, ...).  System headers are pulled in first so their
   prototypes keep the host ABI; afterwards `long` means a 32-bit int. */
#include <stdio.h>
#include <stdlib.h>
#include <stddef.h>
#include <string.h>
#include <math.h>
#include <time.h>
#include <ctype.h>
#include <stdarg.h>
#include <stdint.h>
#define long int
