#include "windows.h"
#define SelectBitmap(dc,b) ((HBITMAP)SelectObject((dc),(HGDIOBJ)(b)))
