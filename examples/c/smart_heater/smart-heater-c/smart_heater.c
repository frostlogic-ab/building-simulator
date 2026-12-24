/* A heater that holds the room at the setpoint. It is the same controller as smart_heater.py.
 *
 * Windows: cl smart_heater.c
 * macOS:   cc -o smart_heater smart_heater.c
 */

#include "equipment_link.h"

#define SETPOINT 21.0 /* degrees C */
#define KP 90.0       /* % of power for each degree that is missing */
#define KI 0.025      /* % more for each degree and round. There is a round every second */

static double integral = 0.0;

static void step(double t)
{
    double err = SETPOINT - link_sensor("room-temperature");
    (void)t; /* This controller does not need the time. */
    integral = clamp(integral + err * KI, 0, 100);
    link_command("heater", clamp(err * KP + integral, 0, 100));
}

static void reset(void)
{
    integral = 0.0;
}

int main(void)
{
    return link_run(step, reset);
}
