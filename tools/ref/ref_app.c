/* main() for the standalone app reference (flyby2/FLYBY.C + win32dib back
   end).  Run it from a directory holding FLYBY.INF and the data files. */
#include <stdio.h>
#include <stdlib.h>
#include "windows.h"

extern int refW, refH, refFrames, refStep;
extern unsigned refSeed;
extern const char *refOut;
int envi(const char *n, int d);

int flyby_main(int ac, char *av[]);
void refDump(void);

int main(void)
{
	char *av[3];
	int ac = 1;
	refW = envi("REF_W", 640);
	refH = envi("REF_H", 480);
	refFrames = envi("REF_FRAMES", 1);
	refStep = envi("REF_STEP_MS", 16);
	refSeed = (unsigned)envi("REF_SEED", 1);
	if (getenv("REF_OUT")) refOut = getenv("REF_OUT");
	av[0] = "FLYBY2.exe";
	if (getenv("REF_TIMESCALE")) { av[1] = getenv("REF_TIMESCALE"); ac = 2; }
	av[ac] = NULL;
	flyby_main(ac, av);
	/* The program ended (X key) before REF_FRAMES: capture the last frame. */
	refDump();
	return 0;
}
