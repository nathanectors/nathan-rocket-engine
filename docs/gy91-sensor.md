# GY-91 sensor observation

Keep the ESC battery disconnected. Wire 3V3 → 3V3, GND → GND,
SDA → GPIO21, SCL → GPIO22 and SDO/SA0 → GND. Leave VIN unconnected.
NCS and CSB should connect to 3V3. If left open, a module may communicate
using onboard pull-ups, but a missing response is inconclusive.

Build with `cargo xtask firmware-build`, then explicitly install firmware
through Setup. In Controller → Advanced diagnostics → GY-91 sensor · live motion,
confirm battery disconnection and select **Start readings**.
The controller must be Disarmed with signal OFF. Move or tilt the sensor by
hand: the X/Y/Z acceleration and rotation-rate graphs and numbers should change.
The separate **Check sensor** action reads chip IDs without configuring sensors.

Live observation reads the motion chip's WHO_AM_I (register 0x75) at
0x68/0x69 and the BMP280 ID (register 0xD0, expected 0x58) at 0x76/0x77.
Usually one address per chip responds. The panel shows the returned ID or
transaction error for each address. A missing BMP280 does not block motion data.
If every address shows `ESP_FAIL`, the I²C transfers were unacknowledged.
With the ESC battery still disconnected, unplug USB before checking power,
ground, SDA and SCL, and tie NCS and CSB to 3V3 before restoring USB power.
Run **Check sensor** again and look for a recognized motion-chip ID.

Motion reads support MPU-6500 (0x70), MPU-9250 (0x71) and MPU-9255 (0x73).
The firmware leaves unknown IDs untouched. For supported chips it wakes the sensor
with the PLL clock, enables the axes, selects ±2 g and ±250 °/s, and enables digital
filtering and raw data-ready status. After startup it waits up to one second for
data-ready before reading a coherent 14-byte burst from 0x3B. Sampling is
approximately 10 Hz; sensor UI updates approximately 2.5 Hz. Acceleration uses
16384 LSB/g, angular velocity 131 LSB/(°/s), die temperature raw/333.87 + 21 °C.
These are uncalibrated sensor-axis readings; gravity is included. At rest the
acceleration magnitude should be about 1 g and rotation rate near zero. Die
temperature is not ambient temperature. No attitude, speed or position is inferred.
Live readings also use the BMP280 factory coefficients for pressure in hPa.
Pressure altitude assumes 1013.25 hPa at sea level. Weather can shift it away
from actual elevation. The compass checks for an [AK8963](https://mm.digikey.com/Volume0/opasdata/d220001/medias/docus/4444/AK8963.pdf)
at 0x0C via MPU bypass and reads factory sensitivity adjustment. Field values
use MPU axes in µT. Hold the board still with +Z up and +X pointing forward.
Heading is relative to magnetic north and is hidden outside the level gate.
Nearby motors and metal can distort it. No local magnetic calibration or
declination correction is applied. Missing optional chips leave motion available.
Install updated firmware through Setup for these additional readings.

The additive `gy91_probe` and `gy91_listen { enabled }` operations require feature
`gy91-probe-gpio21-22-v1`; old firmware remains usable for ordinary control.
Each loop performs at most one transaction, bounded to 10 ms (rounded to RTOS ticks), after serial
processing. Startup delays do not block STOP. Observation stops on request,
STOP/disarm/handshake, loss of the safe state, motion I²C errors, or loss of connection (no accepted heartbeat for 1.5 seconds). There is no duration limit; use **Stop readings** to end
observation. The UI requests stop on hide/leave. Stale readings are labelled
historical; stopped data is not shown as live. Sensor failure never faults or
commands the ESC. Results are connection-local and never saved as arming evidence.
Simulation does not fabricate measurements. Tests never access real devices.

References: [MPU-6500 register map](https://www.ic-components.jp/files/5b/MPU-6500.pdf),
[MPU-9255 register map](https://web.stanford.edu/class/ee267/misc/MPU-9255-Register-Map.pdf),
[MPU9250 register map](https://invensense.tdk.com/wp-content/uploads/2015/02/MPU-9250-Register-Map.pdf),
[MPU9250 product specification](https://mm.digikey.com/Volume0/opasdata/d220001/medias/docus/523/MPU-9250_Rev_1.1.pdf),
[BMP280 datasheet](https://www.bosch-sensortec.com/media/boschsensortec/downloads/datasheets/bst-bmp280-ds001.pdf),
[ESP-IDF 5.3.3 I²C](https://docs.espressif.com/projects/esp-idf/en/v5.3.3/esp32/api-reference/peripherals/i2c.html).

## Rocket tab

Keep the ESC battery disconnected, control Disarmed and signal OFF. Select
**Rocket**, confirm battery disconnection, position the assembly upright on
the ground and press **Start**. The illustration starts immediately. The first
usable acceleration vector defines upright and the first pressure altitude
defines zero height. Stop readings and start again to reset the reference.
Stopping, stale motion data, leaving the tab or reconnecting clears the reference.

The two projections use the initial gravity direction and sensor axes. They
show apparent tilt during slow hand movements. Acceleration can look like tilt.
Rapid rotation or a large deviation from 1 g triggers a tilt uncertainty warning. Load includes
gravity. When available, the starting pressure altitude is subtracted
from recent readings. Multi-second changes indicate possible rising, descending
and changes of vertical speed. Pressure drift and air movement affect the result.
Near starting height cannot establish ground clearance, touchdown or landing.

The four engine percentages are illustrative animation frames. They have no
physical engine mapping, feedback controller or output path. Only GPIO25 remains
supported for manual control. The compass is independent of the visualization.
Updated firmware includes an optional `compass_status` diagnostic during live
observation for bypass, ID, configuration and sample errors.
