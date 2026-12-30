package BuildingSimulatorReference "Reference models of buildings/one-room, buildings/two-rooms and the cooling in equipment/, built on the Modelica Buildings Library"
  package Air = Buildings.Media.Air "Density 1.2 kg/m3 at all temperatures";
  package Water = Buildings.Media.Water;

  constant Modelica.Units.SI.MassFraction dryAir[Air.nX] = {0, 1}
    "Humidity is left out of the first slice";
  constant Modelica.Units.SI.MassFlowRate airMassFlow = Building.airFlow/1000*1.2
    "Air flow of the unit";

  annotation (uses(Modelica(version = "4.1.0"), Buildings(version = "14.0.0")));
end BuildingSimulatorReference;
