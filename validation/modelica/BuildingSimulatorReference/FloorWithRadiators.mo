within BuildingSimulatorReference;
model FloorWithRadiators "buildings/two-rooms: the substation, its pump, two radiators and their rooms. Without an event it holds both rooms at their setpoint"
  constant Modelica.Units.SI.Time never = 1e12;
  parameter Boolean isRealWeather = false;
  parameter Modelica.Units.SI.Time heatingShut = never "Someone closes the shut-off valve before the radiators";
  parameter Modelica.Units.SI.Time pumpStopped = never "The pump stops, and the control valve closes";

  output Modelica.Units.NonSI.Temperature_degC TOutdoor = weather.TOut - 273.15;
  output Real pumpSpeed = pumpShare.y;
  output Real shutOffPosition = shutOff.y_actual;
  output Real radiatorPosition[2] = valve.y_actual;
  output Modelica.Units.SI.MassFlowRate radiatorFlow[2] = valve.m_flow;
  output Modelica.Units.SI.HeatFlowRate radiatorHeat[2] = {-radiator[i].Q_flow for i in 1:2};
  output Modelica.Units.NonSI.Temperature_degC TOffice = office.TAir;
  output Modelica.Units.NonSI.Temperature_degC TCorner = corner.TAir;
  output Modelica.Units.NonSI.Temperature_degC TReturn = back.T - 273.15;

  Weather weather(isReal = isRealWeather);
  FloorRoom office(
    number = 1,
    hasSharedWall = true,
    outsideWalls = 1,
    AWindows = {TwoRooms.officeSouthWindowWidth*TwoRooms.officeSouthWindowHeight},
    hWindows = {TwoRooms.officeSouthWindowHeight[1]});
  FloorRoom corner(
    number = 2,
    hasSharedWall = false,
    outsideWalls = 2,
    AWindows = {TwoRooms.cornerSouthWindowWidth*TwoRooms.cornerSouthWindowHeight,
      TwoRooms.cornerEastWindowWidth*TwoRooms.cornerEastWindowHeight},
    hWindows = {TwoRooms.cornerSouthWindowHeight[1], TwoRooms.cornerEastWindowHeight[1]});
  Substation substation;
  Radiator radiator[2](number = {1, 2});
  RadiatorValve valve[2](number = {1, 2}, each y_start = 0.5);

protected
  constant Modelica.Units.SI.VolumeFlowRate V0 = TwoRooms.pumpFlow/1000;
  constant Modelica.Units.SI.PressureDifference dp0 = 1000*TwoRooms.pumpPressure;
  // The curve that every pump of the engine has: half as much more pressure against shut valves as
  // at the flow that it is built for, and less with the square of the flow.
  constant Real share[:] = {0, 0.2, 0.4, 0.6, 0.8, 1, 1.2, 1.4, 1.6, sqrt(3)};
  DistrictSupply district(TOutdoor = weather.TOut);
  Modelica.Blocks.Sources.Ramp pumpShare(
    height = -1, offset = 1, startTime = pumpStopped, duration = 10);
  Buildings.Fluid.Movers.SpeedControlled_y pump(
    redeclare package Medium = Water,
    per(
      pressure(V_flow = V0*share, dp = {if x < 1.7 then dp0*(1.5 - 0.5*x^2) else 0 for x in share}),
      // Its electricity is not used, so neither is how much of it becomes pressure.
      etaHydMet = Buildings.Fluid.Movers.BaseClasses.Types.HydraulicEfficiencyMethod.NotProvided,
      etaMotMet = Buildings.Fluid.Movers.BaseClasses.Types.MotorEfficiencyMethod.NotProvided),
    addPowerToMedium = false,
    use_riseTime = false,
    allowFlowReversal = false,
    energyDynamics = Modelica.Fluid.Types.Dynamics.SteadyState);
  Buildings.Fluid.FixedResistances.PressureDrop exchangerPressure(
    redeclare package Medium = Water,
    m_flow_nominal = HeatingWater.substationFlow,
    dp_nominal = 1000*TwoRooms.secondaryPressureDrop,
    deltaM = 0.02,
    allowFlowReversal = false);
  Buildings.Fluid.FixedResistances.PressureDrop bypass(
    redeclare package Medium = Water,
    m_flow_nominal = HeatingWater.flowAt(TwoRooms.bypassKvs, dp0),
    dp_nominal = dp0,
    deltaM = 0.02,
    allowFlowReversal = false);
  Buildings.Fluid.Actuators.Valves.TwoWayLinear shutOff(
    redeclare package Medium = Water,
    CvData = Buildings.Fluid.Types.CvTypes.Kv,
    Kv = TwoRooms.shutOffValveKvs,
    m_flow_nominal = sum(HeatingWater.radiatorFlow),
    l = 1e-6,
    allowFlowReversal = false,
    strokeTime = 30,
    y_start = 1);
  Buildings.Fluid.Sensors.TemperatureTwoPort back(
    redeclare package Medium = Water,
    m_flow_nominal = HeatingWater.substationFlow,
    allowFlowReversal = false,
    tau = 0);
  Buildings.Fluid.Sources.Boundary_pT vessel(redeclare package Medium = Water, p = 300000, nPorts = 1);
  Buildings.Controls.Continuous.LimPID thermostat[2](
    each controllerType = Modelica.Blocks.Types.SimpleController.PI,
    each k = 0.5,
    each Ti = 3600,
    each yMax = 1,
    each yMin = 0,
    each xi_start = 0.5);

equation
  connect(weather.weaBus, office.weaBus);
  connect(weather.weaBus, corner.weaBus);
  connect(office.sharedWall, corner.sharedSurface);
  connect(radiator[1].heatPortCon, office.air);
  connect(radiator[1].heatPortRad, office.surfaces);
  connect(radiator[2].heatPortCon, corner.air);
  connect(radiator[2].heatPortRad, corner.surfaces);

  thermostat.u_s = fill(TwoRooms.roomSetpoint, 2);
  thermostat.u_m = {office.TAir, corner.TAir};
  connect(thermostat.y, valve.y);
  shutOff.y = if time < heatingShut then 1 else 0;
  connect(pumpShare.y, pump.y);
  substation.isPumpOn = time < pumpStopped;
  connect(district.y, substation.TDistrict);

  connect(back.port_b, pump.port_a);
  connect(vessel.ports[1], pump.port_a);
  connect(pump.port_b, exchangerPressure.port_a);
  connect(exchangerPressure.port_b, substation.back);
  connect(substation.supply, bypass.port_a);
  connect(bypass.port_b, back.port_a);
  connect(substation.supply, shutOff.port_a);
  for i in 1:2 loop
    connect(shutOff.port_b, valve[i].port_a);
    connect(valve[i].port_b, radiator[i].port_a);
    connect(radiator[i].port_b, back.port_a);
  end for;
end FloorWithRadiators;
